//! What a request must be like to get in at all.
//!
//! There is no sign-in yet, so whoever reaches the port may ask anything. Only programs on this machine can,
//! because the port is on loopback. A web browser is one of them, and it runs pages from everywhere. So a
//! request gets in only when it does not look like one that a foreign page made:
//!
//! - **Host.** A page can make a name of its own lead to loopback. The browser then lets it read the answers,
//!   and names that host.
//! - **Origin**, and `Sec-Fetch-Site`. A browser says with them that a request comes from a foreign page. A
//!   program that is no browser sends neither.
//! - **Content type.** A page can make a browser send a form or plain text anywhere without asking first. It
//!   must ask for JSON, with a request that no operation takes.
//!
//! Every request goes through here before it is known which operation it is for, so no operation can be left
//! out.

use std::net::SocketAddr;

use axum::http::request::Parts;
use axum::http::uri::Authority;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, header};

use crate::limits::Limits;
use crate::problem::{Code, Problem};

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");

/// Lets a request in or not.
#[derive(Clone, Debug)]
pub(crate) struct Door {
    /// Every way to write this node's address in a `Host` header.
    hosts: Vec<String>,
    head_bytes: usize,
    head_fields: usize,
    body_bytes: usize,
}

impl Door {
    /// The door of the node that listens at `address`.
    pub(crate) fn new(address: SocketAddr, limits: &Limits) -> Self {
        let own = match address {
            SocketAddr::V4(address) => address.ip().to_string(),
            SocketAddr::V6(address) => format!("[{}]", address.ip()),
        };
        let names = ["localhost", "127.0.0.1", "[::1]", &own];
        let port = address.port();
        let mut hosts: Vec<String> = names.iter().map(|name| format!("{name}:{port}")).collect();
        if port == 80 {
            // The port that HTTP leaves out.
            hosts.extend(names.map(str::to_owned));
        }
        Self {
            hosts,
            head_bytes: limits.head_bytes,
            head_fields: limits.head_fields,
            body_bytes: limits.body_bytes,
        }
    }

    /// # Errors
    ///
    /// The first reason not to let the request in. Nothing has read its body then.
    pub(crate) fn check(&self, request: &Parts) -> Result<(), Problem> {
        self.check_size(request)?;
        self.check_host(request)?;
        self.check_origin(&request.headers)?;
        if !matches!(request.method, Method::GET | Method::HEAD) {
            check_is_json(&request.headers)?;
        }
        Ok(())
    }

    fn check_size(&self, Parts { uri, headers, .. }: &Parts) -> Result<(), Problem> {
        let target = uri.path().len() + uri.query().map_or(0, str::len);
        let fields = headers.iter();
        let fields = fields.map(|(name, value)| name.as_str().len() + value.len());
        if target + fields.sum::<usize>() > self.head_bytes || headers.len() > self.head_fields {
            let detail = format!(
                "The address and the headers can have {} bytes together, and {} headers.",
                self.head_bytes, self.head_fields
            );
            return Err(Problem::new(Code::HeadTooLarge, detail));
        }
        // A body without this header is cut off while it is read.
        let announced = headers.get(header::CONTENT_LENGTH);
        let announced = announced.and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
        let most = u64::try_from(self.body_bytes).unwrap_or(u64::MAX);
        if announced.is_some_and(|length| length > most) {
            return Err(body_too_large(self.body_bytes));
        }
        Ok(())
    }

    fn check_host(&self, Parts { uri, headers, .. }: &Parts) -> Result<(), Problem> {
        let named = only(headers, &header::HOST).and_then(|host| host.to_str().ok());
        // A target that is a whole address counts before the header.
        let is_ours = named.is_some_and(|host| self.is_this_node(host))
            && uri
                .authority()
                .map(Authority::as_str)
                .is_none_or(|host| self.is_this_node(host));
        if is_ours {
            return Ok(());
        }
        Err(Problem::new(
            Code::ForeignHost,
            "The Host header must name this node by a loopback address, or as localhost, with its port.",
        ))
    }

    fn check_origin(&self, headers: &HeaderMap) -> Result<(), Problem> {
        let is_ours = |origin: &HeaderValue| {
            let origin = origin.to_str().ok();
            let host = origin.and_then(|origin| origin.strip_prefix("http://"));
            host.is_some_and(|host| self.is_this_node(host))
        };
        let from_this_node = |site: &HeaderValue| *site == "same-origin" || *site == "none";
        if headers.get_all(header::ORIGIN).iter().all(is_ours)
            && headers.get_all(SEC_FETCH_SITE).iter().all(from_this_node)
        {
            return Ok(());
        }
        Err(Problem::new(
            Code::ForeignOrigin,
            "A web page from somewhere else sent this, and the node takes none from there.",
        ))
    }

    fn is_this_node(&self, host: &str) -> bool {
        self.hosts.iter().any(|own| own.eq_ignore_ascii_case(host))
    }
}

pub(crate) fn body_too_large(most: usize) -> Problem {
    let detail = format!("A body can have {most} bytes.");
    Problem::new(Code::BodyTooLarge, detail)
}

/// Whether the body says that it is `application/json`, with any parameters.
fn check_is_json(headers: &HeaderMap) -> Result<(), Problem> {
    let kind = only(headers, &header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok());
    let essence = kind.and_then(|kind| kind.split(';').next());
    if essence.is_some_and(|essence| essence.trim().eq_ignore_ascii_case("application/json")) {
        return Ok(());
    }
    Err(Problem::new(
        Code::NotJson,
        "Send the header Content-Type: application/json, and the change as JSON.",
    ))
}

/// The value of a header that is there once. Two of them are two statements, and nobody knows which counts.
pub(crate) fn only<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    values.next().filter(|_| values.next().is_none())
}
