use std::convert::Infallible;
use std::fmt;

#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("network access is not available in this build")
    }
}

impl std::error::Error for Error {}

pub struct RequestBuilder;

pub fn post(_url: &str) -> RequestBuilder {
    RequestBuilder
}

impl RequestBuilder {
    pub fn header(self, _name: &str, _value: &str) -> Self {
        self
    }

    pub fn send(self, _body: &[u8]) -> Result<Response, Error> {
        Err(Error)
    }
}

pub struct Response(Infallible);

impl Response {
    pub fn into_body(self) -> Body {
        match self.0 {}
    }
}

pub struct Body(Infallible);

impl Body {
    pub fn read_to_string(self) -> Result<String, Error> {
        match self.0 {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn requests_fail() {
        assert!(super::post("https://example.com").header("a", "b").send(b"").is_err());
    }
}
