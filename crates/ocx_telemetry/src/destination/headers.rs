// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `name=value[,name=value…]` header grammar and the names no source may set.

use http::{HeaderName, HeaderValue};
use percent_encoding::percent_decode_str;
use secrecy::SecretString;

/// Why a header cannot be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    /// The name is not an HTTP token, the value is not a legal header value, or the pair has no `=`.
    Malformed,
    /// The name is well formed but is one OCX sets itself.
    Refused,
}

/// One header ready to send: the lower-cased name and its secret value, or the [`Fault`]. Never
/// carries any part of the input back.
pub(super) fn checked(name: &str, value: &str) -> Result<(String, SecretString), Fault> {
    let name = HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| Fault::Malformed)?;
    if ocx_config::telemetry::REFUSED_HEADER_NAMES.contains(&name.as_str()) {
        return Err(Fault::Refused);
    }
    HeaderValue::from_bytes(value.as_bytes()).map_err(|_| Fault::Malformed)?;
    Ok((name.as_str().to_owned(), SecretString::from(value)))
}

/// Parses the OTel header grammar, percent-decoding each value as UTF-8; one bad pair refuses the
/// whole list, so a half-parsed credential is never sent.
pub(super) fn parse(list: &str) -> Result<Vec<(String, SecretString)>, Fault> {
    list.split(',')
        .map(|pair| {
            let (name, value) = pair.split_once('=').ok_or(Fault::Malformed)?;
            checked(
                name,
                &percent_decode_str(value).decode_utf8().map_err(|_| Fault::Malformed)?,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    fn pairs(list: &str) -> Option<Vec<(String, String)>> {
        parse(list).ok().map(|headers| {
            headers
                .into_iter()
                .map(|(name, value)| (name, value.expose_secret().to_owned()))
                .collect()
        })
    }

    #[test]
    fn header_variable_grammar() {
        let expected = |entries: &[(&str, &str)]| {
            Some(
                entries
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        // Valid: names trimmed and lower-cased, values percent-decoded, `=` kept inside a value.
        assert_eq!(pairs("a=1"), expected(&[("a", "1")]));
        assert_eq!(
            pairs(" X-Team = blue ,authorization=Bearer%20abc%3D%3D"),
            expected(&[("x-team", " blue "), ("authorization", "Bearer abc==")])
        );
        assert_eq!(pairs("k=a=b"), expected(&[("k", "a=b")]));
        assert_eq!(pairs("empty="), expected(&[("empty", "")]));
        assert_eq!(pairs("x-utf8=caf%C3%A9"), expected(&[("x-utf8", "café")]));

        // Refused: the whole variable is invalid, never a partial list.
        for bad in [
            "",
            ",",
            "a=1,",
            "a=1,,b=2",
            "novalue",
            "a=1,novalue",
            "=value",
            " =value",
            "bad name=1",
            "bad:name=1",
            "na\u{e9}me=1",
            "a=%FF",
            "a=%00",
            "a=%0D%0Ax-injected%3A1",
            "a=%0A",
        ] {
            assert_eq!(parse(bad).err(), Some(Fault::Malformed), "{bad:?} must be malformed");
        }
        for name in [
            "host",
            "Host",
            "content-length",
            "CONTENT-TYPE",
            "content-encoding",
            "Content-Encoding",
            "user-agent",
            "USER-AGENT",
            "transfer-encoding",
            "connection",
            "keep-alive",
            "proxy-connection",
            "te",
            "trailer",
            "upgrade",
        ] {
            assert_eq!(
                parse(&format!("a=1,{name}=x")).err(),
                Some(Fault::Refused),
                "{name} must be refused, not malformed"
            );
        }
    }
}
