// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Destination selection: endpoint, headers, timeout and protocol for an armed run.

mod endpoint;
mod headers;

use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use ocx_config::telemetry::{DEFAULT_TIMEOUT_MILLIS, TIMEOUT_MILLIS, TelemetryConfig};
use ocx_oci::ssrf::{Route, is_loopback_name};
use secrecy::SecretString;
use url::{Host, Url};

use endpoint::EndpointPath;
pub(crate) use endpoint::is_refused_address;
use headers::Fault;

pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_millis(DEFAULT_TIMEOUT_MILLIS);
const SUPPORTED_PROTOCOL: &str = "http/protobuf";

/// Which input family named the destination, for the debug audit line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DestinationFamily {
    /// The merged `[telemetry]` section and `OCX_TELEMETRY_HEADERS`.
    OcxConfig,
    /// `OTEL_EXPORTER_OTLP_LOGS_*`.
    OtelLogs,
    /// `OTEL_EXPORTER_OTLP_*`.
    Otel,
}

impl DestinationFamily {
    /// The spelling the debug audit line uses.
    fn label(self) -> &'static str {
        match self {
            Self::OcxConfig => "[telemetry]",
            Self::OtelLogs => "OTEL_EXPORTER_OTLP_LOGS_*",
            Self::Otel => "OTEL_EXPORTER_OTLP_*",
        }
    }
}

/// A usable collector destination.
#[derive(Clone)]
pub struct Destination {
    /// The full logs URL, `/v1/logs` already appended where the source asked for it.
    pub(crate) endpoint: Url,
    /// Header name and secret value, in send order.
    pub(crate) headers: Vec<(String, SecretString)>,
    /// Connect and total deadline of the export.
    pub(crate) timeout: Duration,
    /// The input family that named it.
    pub(crate) family: DestinationFamily,
}

impl Destination {
    /// The endpoint with its query and fragment dropped: the only form of it that reaches a log
    /// line or a `Debug` impl, since an `?api-key=` sits in the query.
    fn scrubbed_endpoint(&self) -> Url {
        let mut url = self.endpoint.clone();
        url.set_query(None);
        url.set_fragment(None);
        url
    }

    /// The debug audit line: the scrubbed URL, the family that selected it and the header names.
    /// A header value never appears.
    pub(crate) fn audit_line(&self) -> String {
        let url = self.scrubbed_endpoint();
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        format!(
            "telemetry: destination {url} ({}), headers [{}]",
            self.family.label(),
            names.join(", ")
        )
    }
}

impl Destination {
    /// The warning for headers that would cross the network in clear text, decided without I/O.
    ///
    /// Raised for any header on an `http://` endpoint unless the host is spelled as loopback: a
    /// loopback IP literal or a `localhost` or `*.localhost` name. Whether those stay on this host
    /// depends on the route and, for a name, on what it resolves to, which only the client knows: see
    /// [`Destination::loopback_warning`]. The warning names the input family, never a value or the URL.
    /// Not an error: operators run plaintext collectors inside their own network.
    pub(crate) fn plaintext_headers_warning(&self) -> Option<String> {
        if !self.sends_headers_in_clear() {
            return None;
        }
        let stays_local = match self.endpoint.host()? {
            Host::Domain(name) => is_loopback_name(name),
            Host::Ipv4(address) => address.is_loopback(),
            Host::Ipv6(address) => address.is_loopback(),
        };
        (!stays_local).then(|| self.plaintext_warning())
    }

    /// The warning for a loopback-spelled endpoint, raised unless the dial is direct and, for a name,
    /// every address it resolved to is loopback. A proxied dial carries no addresses: the proxy
    /// resolves the name or reads the literal, so the headers leave this host.
    pub(crate) fn loopback_warning(&self, route: Route, resolved: &[SocketAddr]) -> Option<String> {
        if !self.sends_headers_in_clear() {
            return None;
        }
        let local = match self.endpoint.host()? {
            Host::Domain(name) if is_loopback_name(name) => {
                route == Route::Direct
                    && !resolved.is_empty()
                    && resolved.iter().all(|address| address.ip().is_loopback())
            }
            Host::Ipv4(address) if address.is_loopback() => route == Route::Direct,
            Host::Ipv6(address) if address.is_loopback() => route == Route::Direct,
            _ => return None,
        };
        (!local).then(|| self.plaintext_warning())
    }

    fn sends_headers_in_clear(&self) -> bool {
        self.endpoint.scheme() == "http" && !self.headers.is_empty()
    }

    fn plaintext_warning(&self) -> String {
        format!(
            "telemetry headers from {} may leave this host over plain http; use an https endpoint or remove the headers",
            self.family.label()
        )
    }
}

// Names only: a header value is a credential and `Debug` output reaches logs and test failures.
impl fmt::Debug for Destination {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        formatter
            .debug_struct("Destination")
            .field("endpoint", &self.scrubbed_endpoint().as_str())
            .field("header_names", &names)
            .field("timeout", &self.timeout)
            .field("family", &self.family)
            .finish()
    }
}

/// The destination the armed run sends to, with the warnings its inputs raised.
///
/// Source order: the merged `[telemetry]` endpoint, else `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT`, else
/// `OTEL_EXPORTER_OTLP_ENDPOINT`. A source's endpoint, headers, timeout and protocol never mix with
/// another's, and the `OTEL_EXPORTER_OTLP_*` variables are not read at all when the section names
/// the endpoint. An unusable input selected by the winning source yields no destination and one
/// warning, never a value.
pub(crate) fn select(section: Option<&TelemetryConfig>) -> (Option<Destination>, Vec<String>) {
    let mut warnings = Vec::new();
    let chosen = if let Some(section) = section
        && let Some(endpoint) = section.endpoint.as_deref()
    {
        Some(from_section(section, endpoint))
    } else if let Some(endpoint) = ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT.get() {
        warn_unused_ocx_headers(section, &mut warnings);
        warn_unused_generic_headers(OtelSource::Logs, &mut warnings);
        Some(from_otel(&endpoint, OtelSource::Logs, &mut warnings))
    } else if let Some(endpoint) = ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT.get() {
        warn_unused_ocx_headers(section, &mut warnings);
        warn_unused_generic_headers(OtelSource::Generic, &mut warnings);
        Some(from_otel(&endpoint, OtelSource::Generic, &mut warnings))
    } else {
        None
    };
    match chosen {
        Some(Ok(destination)) => {
            warnings.extend(destination.plaintext_headers_warning());
            (Some(destination), warnings)
        }
        Some(Err(warning)) => {
            warnings.push(warning);
            (None, warnings)
        }
        None => (None, warnings),
    }
}

/// Rank one: the merged `[telemetry]` section, with `OCX_TELEMETRY_HEADERS` merged over its headers.
fn from_section(section: &TelemetryConfig, endpoint: &str) -> Result<Destination, String> {
    let url = endpoint::parse(endpoint, EndpointPath::AppendLogs)
        .ok_or("telemetry sends nothing: [telemetry] endpoint is not usable; use an http or https URL without credentials and not on a link-local or cloud-metadata address, or remove it")?;
    let mut merged = Vec::new();
    for (name, value) in section.header_entries() {
        // The config loader already marked a section with a malformed or refused header unusable, so
        // a loaded file never gets here with one; any fault maps to the malformed text defensively.
        let (name, value) = headers::checked(name, value.expose()).map_err(|_| {
            "telemetry sends nothing: [telemetry] headers has a name or value that cannot be sent; fix or remove it"
        })?;
        put(&mut merged, name, value);
    }
    if let Some(variable) = ocx_env::OCX_TELEMETRY_HEADERS
        .get()
        .map_err(|error| format!("telemetry is off: {error}"))?
    {
        let parsed = headers::parse(variable.expose()).map_err(|fault| {
            unusable_headers(
                "telemetry is off",
                ocx_env::OCX_TELEMETRY_HEADERS.declaration().name,
                fault,
            )
        })?;
        // A name the system tier set is the operator's; the user's variable may add names, not replace them.
        let locked: Vec<String> = if section.system_locked {
            merged.iter().map(|(name, _)| name.clone()).collect()
        } else {
            Vec::new()
        };
        for (name, value) in parsed {
            if !locked.contains(&name) {
                put(&mut merged, name, value);
            }
        }
    }
    Ok(Destination {
        endpoint: url,
        headers: merged,
        // The loader already range-checked `timeout`, so only the default needs filling in.
        timeout: section.timeout.map_or(DEFAULT_TIMEOUT, Duration::from_millis),
        family: DestinationFamily::OcxConfig,
    })
}

/// Which `OTEL_EXPORTER_OTLP_*` endpoint named the destination.
#[derive(Clone, Copy)]
enum OtelSource {
    /// `…_LOGS_ENDPOINT`, used as written.
    Logs,
    /// `…_ENDPOINT`, which gets `/v1/logs`.
    Generic,
}

/// Ranks two and three: the `OTEL_EXPORTER_OTLP_*` variables, and nothing from `[telemetry]`.
fn from_otel(endpoint: &str, source: OtelSource, warnings: &mut Vec<String>) -> Result<Destination, String> {
    let (endpoint_var, path, family) = match source {
        OtelSource::Logs => (
            &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
            EndpointPath::AsGiven,
            DestinationFamily::OtelLogs,
        ),
        OtelSource::Generic => (
            &ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT,
            EndpointPath::AppendLogs,
            DestinationFamily::Otel,
        ),
    };
    let url = endpoint::parse(endpoint, path).ok_or_else(|| {
        format!(
            "telemetry sends nothing: {} is not usable; use an http or https URL without credentials and not on a link-local or cloud-metadata address, or unset it",
            endpoint_var.name
        )
    })?;

    let protocol = ocx_env::OTEL_EXPORTER_OTLP_LOGS_PROTOCOL
        .get()
        .map(|value| (value, ocx_env::OTEL_EXPORTER_OTLP_LOGS_PROTOCOL.name))
        .or_else(|| {
            ocx_env::OTEL_EXPORTER_OTLP_PROTOCOL
                .get()
                .map(|value| (value, ocx_env::OTEL_EXPORTER_OTLP_PROTOCOL.name))
        });
    if let Some((value, name)) = protocol
        && !value.eq_ignore_ascii_case(SUPPORTED_PROTOCOL)
    {
        return Err(format!(
            "telemetry sends nothing: {name} must be http/protobuf; set it to http/protobuf, or unset it"
        ));
    }

    let headers_var = otel_headers_var(source);
    let mut merged = Vec::new();
    if let Some(variable) = headers_var
        .get()
        .map_err(|error| format!("telemetry is off: {error}"))?
    {
        let parsed = headers::parse(variable.expose())
            .map_err(|fault| unusable_headers("telemetry sends nothing", headers_var.declaration().name, fault))?;
        for (name, value) in parsed {
            put(&mut merged, name, value);
        }
    }

    let timeout = otel_timeout(warnings);

    Ok(Destination {
        endpoint: url,
        headers: merged,
        timeout,
        family,
    })
}

/// The warning for a headers variable that cannot be sent, naming the variable and never a value.
fn unusable_headers(lead: &str, variable: &str, fault: Fault) -> String {
    match fault {
        Fault::Malformed => format!("{lead}: {variable} is malformed; use name=value pairs, or unset it"),
        Fault::Refused => {
            format!("{lead}: {variable} names a header OCX sets itself; remove that pair, or unset it")
        }
    }
}

/// The headers variable that supplies a destination named by `source`: the generic one only when
/// the endpoint is the generic one and no logs-specific headers are set.
fn otel_headers_var(source: OtelSource) -> &'static ocx_env::SecretVar {
    match source {
        OtelSource::Generic if !ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.is_set() => {
            &ocx_env::OTEL_EXPORTER_OTLP_HEADERS
        }
        OtelSource::Logs | OtelSource::Generic => &ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS,
    }
}

/// The `OTEL_EXPORTER_OTLP_*` timeout; a value that is not whole milliseconds in range falls back
/// to the default and warns once, naming the variable and never its value.
fn otel_timeout(warnings: &mut Vec<String>) -> Duration {
    let Some((raw, name)) = ocx_env::OTEL_EXPORTER_OTLP_LOGS_TIMEOUT
        .get()
        .map(|value| (value, ocx_env::OTEL_EXPORTER_OTLP_LOGS_TIMEOUT.name))
        .or_else(|| {
            ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT
                .get()
                .map(|value| (value, ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT.name))
        })
    else {
        return DEFAULT_TIMEOUT;
    };
    match raw.parse::<u64>().ok().filter(|millis| TIMEOUT_MILLIS.contains(millis)) {
        Some(millis) => Duration::from_millis(millis),
        None => {
            warnings.push(format!(
                "telemetry uses the default timeout of 500 ms: {name} is not whole milliseconds from {} to {}; fix or unset it",
                TIMEOUT_MILLIS.start(),
                TIMEOUT_MILLIS.end()
            ));
            DEFAULT_TIMEOUT
        }
    }
}

/// `OTEL_EXPORTER_OTLP_HEADERS` is read only when the generic endpoint names the destination and no
/// logs headers are set; anywhere else it is ignored, and the operator is told once.
fn warn_unused_generic_headers(source: OtelSource, warnings: &mut Vec<String>) {
    if ocx_env::OTEL_EXPORTER_OTLP_HEADERS.is_set()
        && !std::ptr::eq(otel_headers_var(source), &ocx_env::OTEL_EXPORTER_OTLP_HEADERS)
    {
        warnings.push(format!(
            "telemetry ignores {} when OTEL_EXPORTER_OTLP_LOGS_* variables name the endpoint or the headers; move the headers to {}",
            ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration().name,
            ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.declaration().name,
        ));
    }
}

/// `[telemetry].headers` and `OCX_TELEMETRY_HEADERS` belong to a `[telemetry]` destination; when an
/// `OTEL_EXPORTER_OTLP_*` endpoint wins they are not sent, and the operator is told once.
fn warn_unused_ocx_headers(section: Option<&TelemetryConfig>, warnings: &mut Vec<String>) {
    let in_section = section.is_some_and(|section| section.header_names().next().is_some());
    if in_section || ocx_env::OCX_TELEMETRY_HEADERS.is_set() {
        warnings.push(format!(
            "telemetry headers from [telemetry] and {} are not sent to a destination named by OTEL_EXPORTER_OTLP_* variables; set a [telemetry] endpoint to send them, or remove them",
            ocx_env::OCX_TELEMETRY_HEADERS.declaration().name
        ));
    }
}

/// Adds a header, replacing an earlier one of the same name.
fn put(headers: &mut Vec<(String, SecretString)>, name: String, value: SecretString) {
    headers.retain(|(existing, _)| *existing != name);
    headers.push((name, value));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_env::overrides::lock;
    use secrecy::ExposeSecret as _;

    use crate::testing::{clear, headers, section_with};

    #[test]
    fn debug_prints_header_names_and_never_their_values() {
        let destination = Destination {
            endpoint: Url::parse("https://collector.example:4318/v1/logs").expect("literal URL"),
            headers: vec![("authorization".to_owned(), SecretString::from("hunter2-token"))],
            timeout: Duration::from_millis(500),
            family: DestinationFamily::OcxConfig,
        };

        let printed = format!("{destination:?}");

        assert!(printed.contains("authorization"), "{printed}");
        assert!(!printed.contains("hunter2-token"), "{printed}");
    }

    #[test]
    fn audit_line_drops_the_query_and_every_header_value() {
        let destination = Destination {
            endpoint: Url::parse("https://collector.example:4318/v1/logs?api-key=query-secret").expect("literal URL"),
            headers: vec![
                ("authorization".to_owned(), SecretString::from("header-secret")),
                ("x-team".to_owned(), SecretString::from("blue")),
            ],
            timeout: Duration::from_millis(500),
            family: DestinationFamily::Otel,
        };

        let line = destination.audit_line();

        assert_eq!(
            line,
            "telemetry: destination https://collector.example:4318/v1/logs (OTEL_EXPORTER_OTLP_*), headers [authorization, x-team]"
        );
        for secret in ["api-key", "query-secret", "header-secret", "blue"] {
            assert!(!line.contains(secret), "{line}");
        }
    }

    fn plaintext_case(endpoint: &str, headers: &[&str]) -> Destination {
        Destination {
            endpoint: Url::parse(endpoint).expect("literal URL"),
            headers: headers
                .iter()
                .map(|name| ((*name).to_owned(), SecretString::from("value-never-printed")))
                .collect(),
            timeout: Duration::from_millis(500),
            family: DestinationFamily::OcxConfig,
        }
    }

    #[test]
    fn plaintext_warning_names_the_source_and_never_a_value() {
        let warning = plaintext_case(
            "http://collector.internal:4318/v1/logs?k=query-secret",
            &["authorization"],
        )
        .plaintext_headers_warning()
        .expect("headers over plain http to a named host warn");
        assert!(warning.contains("[telemetry]"), "{warning}");
        for secret in ["value-never-printed", "query-secret", "collector.internal"] {
            assert!(!warning.contains(secret), "{warning}");
        }
    }

    #[test]
    fn the_gate_warns_for_every_endpoint_not_spelled_as_loopback() {
        for (endpoint, headers, warns) in [
            ("http://collector.internal:4318", &["authorization"][..], true),
            ("http://10.0.0.7:4318", &["authorization"], true),
            ("https://collector.internal:4318", &["authorization"], false),
            ("http://collector.internal:4318", &[], false),
            // Loopback spellings are judged by the client, once the route and the addresses are known.
            ("http://127.0.0.1:4318", &["authorization"], false),
            ("http://[::1]:4318", &["authorization"], false),
            ("http://localhost:4318", &["authorization"], false),
            ("http://app.localhost:4318", &["authorization"], false),
        ] {
            let got = plaintext_case(endpoint, headers).plaintext_headers_warning().is_some();
            assert_eq!(got, warns, "{endpoint} with {headers:?}");
        }
    }

    #[test]
    fn a_loopback_spelling_warns_unless_direct_and_resolved_only_to_loopback() {
        let loopback_v4: SocketAddr = "127.0.0.1:4318".parse().expect("literal");
        let loopback_v6: SocketAddr = "[::1]:4318".parse().expect("literal");
        let outside: SocketAddr = "10.0.0.9:4318".parse().expect("literal");
        for (endpoint, headers, route, resolved, warns) in [
            (
                "http://localhost:4318",
                &["authorization"][..],
                Route::Direct,
                &[loopback_v4][..],
                false,
            ),
            (
                "http://app.localhost:4318",
                &["authorization"],
                Route::Direct,
                &[loopback_v6, loopback_v4],
                false,
            ),
            (
                "http://app.localhost:4318",
                &["authorization"],
                Route::Direct,
                &[loopback_v4, outside],
                true,
            ),
            (
                "http://app.localhost:4318",
                &["authorization"],
                Route::Direct,
                &[outside],
                true,
            ),
            ("http://localhost:4318", &["authorization"], Route::Proxied, &[], true),
            ("http://localhost:4318", &["authorization"], Route::Direct, &[], true),
            ("http://localhost:4318", &[], Route::Proxied, &[], false),
            ("https://localhost:4318", &["authorization"], Route::Proxied, &[], false),
            // A loopback literal has no answer to judge: the route alone decides.
            ("http://127.0.0.1:4318", &["authorization"], Route::Direct, &[], false),
            ("http://[::1]:4318", &["authorization"], Route::Direct, &[], false),
            ("http://127.0.0.1:4318", &["authorization"], Route::Proxied, &[], true),
            ("http://[::1]:4318", &["authorization"], Route::Proxied, &[], true),
            ("http://127.0.0.1:4318", &[], Route::Proxied, &[], false),
            // Not a loopback spelling: the gate already judged it.
            (
                "http://collector.internal:4318",
                &["authorization"],
                Route::Direct,
                &[outside],
                false,
            ),
        ] {
            let got = plaintext_case(endpoint, headers)
                .loopback_warning(route, resolved)
                .is_some();
            assert_eq!(got, warns, "{endpoint} {route:?} {resolved:?}");
        }
    }

    fn section_with_endpoint() -> TelemetryConfig {
        let mut section = TelemetryConfig::default();
        section.endpoint = Some("https://collector.example:4318".to_owned());
        section
    }

    /// An unresolvable `OCX_TELEMETRY_HEADERS` reference turns export off with exactly one warning
    /// that names the variable and the reference, and none of the referenced content.
    #[test]
    fn an_unresolvable_headers_reference_turns_export_off_with_one_warning() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        let sentinel = "sentinel-header-content";
        // Larger than the cap, so the read is refused while the file does hold the sentinel.
        let oversize = dir.path().join("oversize");
        std::fs::write(
            &oversize,
            format!("x-ocx={sentinel}{}", "a".repeat(ocx_env::MAX_REFERENCED_SECRET_BYTES)),
        )
        .expect("write");
        let missing = dir.path().join("absent");
        let section = section_with_endpoint();

        for path in [oversize, missing] {
            env.set(
                ocx_env::OCX_TELEMETRY_HEADERS.declaration(),
                format!("file://{}", path.display()),
            );
            let (destination, warnings) = select(Some(&section));
            assert!(destination.is_none(), "no destination for {}", path.display());
            assert_eq!(warnings.len(), 1, "{warnings:?}");
            let warning = &warnings[0];
            assert!(warning.starts_with("telemetry is off: "), "{warning}");
            assert!(warning.contains("OCX_TELEMETRY_HEADERS"), "{warning}");
            assert!(warning.contains(&*path.to_string_lossy()), "{warning}");
            assert!(!warning.contains(sentinel), "{warning}");
        }
    }

    /// A readable reference supplies the headers.
    #[test]
    fn a_headers_file_reference_supplies_the_headers() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("headers");
        std::fs::write(&path, "x-ocx=from-file\n").expect("write");
        env.set(
            ocx_env::OCX_TELEMETRY_HEADERS.declaration(),
            format!("file://{}", path.display()),
        );
        let (destination, warnings) = select(Some(&section_with_endpoint()));
        let destination = destination.expect("a readable reference resolves");
        assert!(warnings.iter().all(|w| !w.contains("is off")), "{warnings:?}");
        assert_eq!(destination.headers.len(), 1);
        assert_eq!(destination.headers[0].0, "x-ocx");
    }

    /// A destination named by `OTEL_EXPORTER_OTLP_*` never reads `OCX_TELEMETRY_HEADERS`: its
    /// presence is checked, so an unreadable reference there is not an error.
    #[test]
    fn presence_check_of_unused_ocx_headers_reads_no_file() {
        let env = ocx_env::overrides::lock();
        let dir = tempfile::tempdir().expect("tempdir");
        env.remove(ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT.declaration());
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://collector.example:4318");
        env.set(
            ocx_env::OCX_TELEMETRY_HEADERS.declaration(),
            format!("file://{}", dir.path().join("absent").display()),
        );
        let (destination, warnings) = select(None);
        assert!(destination.is_some(), "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("are not sent")), "{warnings:?}");
        assert!(warnings.iter().all(|w| !w.contains("telemetry is off")), "{warnings:?}");
    }

    /// Armed or not makes no difference here: `select` reads neither the switch nor the opt-outs.
    fn selected(section: Option<TelemetryConfig>) -> (Option<Destination>, Vec<String>) {
        select(section.as_ref())
    }

    fn header_names(destination: &Destination) -> Vec<&str> {
        let mut names: Vec<&str> = destination.headers.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        names
    }

    /// Whether the header `name` carries `expected`; a mismatch must never print a value.
    fn header_is(destination: &Destination, name: &str, expected: &str) -> bool {
        destination
            .headers
            .iter()
            .any(|(sent, value)| sent == name && value.expose_secret() == expected)
    }

    /// The section names the endpoint; no OTEL header is sent, none is read.
    #[test]
    fn the_section_endpoint_wins_over_every_otel_variable() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://other.example");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT, "9000");
        env.set(ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration(), "x-otel=generic");
        env.set(ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.declaration(), "x-otel=logs");
        env.set(
            ocx_env::OCX_TELEMETRY_HEADERS.declaration(),
            "x-team=blue,authorization=from%20env",
        );
        let file = section_with(|file| {
            file.endpoint = Some("https://c.example:4318".to_owned());
            file.headers = headers(&[("authorization", "from-file"), ("x-file", "1")]);
            file.timeout = Some(800);
            file.protocol = Some("HTTP/Protobuf".to_owned());
        });
        let (destination, warnings) = selected(Some(file));
        let destination = destination.expect("the section's endpoint is selected");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(destination.endpoint.as_str(), "https://c.example:4318/v1/logs");
        assert_eq!(destination.family, DestinationFamily::OcxConfig);
        assert_eq!(destination.timeout, Duration::from_millis(800));
        assert_eq!(header_names(&destination), ["authorization", "x-file", "x-team"]);
        assert!(
            header_is(&destination, "authorization", "from env"),
            "the variable wins per name"
        );
        assert!(header_is(&destination, "x-file", "1"));
    }

    #[test]
    fn a_system_locked_section_header_beats_the_variable() {
        let env = lock();
        clear(&env);
        env.set(
            ocx_env::OCX_TELEMETRY_HEADERS.declaration(),
            "x-team=blue,authorization=from%20env",
        );
        let locked = section_with(|locked| {
            locked.endpoint = Some("https://c.example/otlp/".to_owned());
            locked.headers = headers(&[("authorization", "locked")]);
            locked.lock_as_system();
        });
        let (destination, _) = selected(Some(locked));
        let destination = destination.expect("a locked section still selects its endpoint");
        assert_eq!(destination.endpoint.as_str(), "https://c.example/otlp/v1/logs");
        assert_eq!(destination.timeout, Duration::from_millis(500));
        assert!(header_is(&destination, "authorization", "locked"), "locked names win");
        assert!(header_is(&destination, "x-team", "blue"), "other names still add");
    }

    /// The logs endpoint is used verbatim with the logs headers and timeout only.
    #[test]
    fn the_logs_endpoint_is_used_verbatim_with_the_logs_inputs_only() {
        let env = lock();
        clear(&env);
        env.set(
            &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
            "https://logs.example:4318/custom",
        );
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://generic.example");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_LOGS_TIMEOUT, "2000");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT, "1500");
        env.set(ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.declaration(), "x-logs=1");
        env.set(ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration(), "x-generic=1");
        let (destination, warnings) = selected(None);
        let destination = destination.expect("the logs endpoint is selected");
        assert_eq!(warnings.len(), 1, "the ignored generic headers warn once: {warnings:?}");
        assert!(warnings[0].contains("OTEL_EXPORTER_OTLP_HEADERS"), "{warnings:?}");
        assert!(!warnings[0].contains("x-generic"), "{warnings:?}");
        assert_eq!(destination.endpoint.as_str(), "https://logs.example:4318/custom");
        assert_eq!(destination.family, DestinationFamily::OtelLogs);
        assert_eq!(destination.timeout, Duration::from_millis(2000));
        assert_eq!(header_names(&destination), ["x-logs"]);

        // OCX header sources are not sent and one warning names both.
        env.set(ocx_env::OCX_TELEMETRY_HEADERS.declaration(), "x-ocx=secret-token");
        let file = section_with(|file| file.headers = headers(&[("x-file", "file-token")]));
        let (destination, warnings) = selected(Some(file));
        let destination = destination.expect("the logs endpoint is still selected");
        assert_eq!(header_names(&destination), ["x-logs"]);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("OCX_TELEMETRY_HEADERS"), "{warnings:?}");
        assert!(warnings[0].contains("[telemetry]"), "{warnings:?}");
        assert!(warnings[0].ends_with("or remove them"), "{warnings:?}");
        assert!(warnings[1].contains("OTEL_EXPORTER_OTLP_HEADERS"), "{warnings:?}");
        assert!(!warnings.concat().contains("secret-token") && !warnings.concat().contains("file-token"));
    }

    /// The generic endpoint gets `/v1/logs`; logs headers win over generic ones when set.
    #[test]
    fn the_generic_endpoint_gets_the_logs_path_and_logs_headers_win() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example:4318/otlp/");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT, "1500");
        env.set(ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration(), "x-generic=1");
        let (destination, _) = selected(None);
        let destination = destination.expect("the generic endpoint is selected");
        assert_eq!(destination.endpoint.as_str(), "https://c.example:4318/otlp/v1/logs");
        assert_eq!(destination.family, DestinationFamily::Otel);
        assert_eq!(destination.timeout, Duration::from_millis(1500));
        assert_eq!(header_names(&destination), ["x-generic"]);
        env.set(ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.declaration(), "x-logs=1");
        let (destination, _) = selected(None);
        assert_eq!(
            header_names(&destination.expect("the generic endpoint is selected")),
            ["x-logs"]
        );
    }

    #[test]
    fn nothing_naming_a_destination_selects_none() {
        let env = lock();
        clear(&env);
        let (destination, warnings) = selected(None);
        assert!(destination.is_none(), "{destination:?}");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// A selected protocol other than http/protobuf sends nothing and warns once.
    #[test]
    fn a_protocol_other_than_http_protobuf_selects_none_and_warns_once() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_PROTOCOL, "grpc");
        let (destination, warnings) = selected(None);
        assert!(destination.is_none(), "{destination:?}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("OTEL_EXPORTER_OTLP_PROTOCOL"), "{warnings:?}");
    }

    /// A bad OTEL timeout falls back to 500 ms; the bounds 1 and 10000 are accepted.
    #[test]
    fn the_otel_timeout_bounds_are_one_and_ten_thousand_milliseconds() {
        for (value, expected) in [("0", 500), ("10001", 500), ("abc", 500), ("1", 1), ("10000", 10_000)] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
            env.set(&ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT, value);
            let (destination, warnings) = selected(None);
            let destination = destination.unwrap_or_else(|| panic!("timeout {value:?} must keep the destination"));
            assert_eq!(
                destination.timeout,
                Duration::from_millis(expected),
                "timeout {value:?}"
            );
            let bad = matches!(value, "0" | "10001" | "abc");
            assert_eq!(warnings.len(), usize::from(bad), "timeout {value:?}: {warnings:?}");
        }
    }

    #[test]
    fn a_bad_otel_timeout_falls_back_and_warns_once_naming_the_variable() {
        for (generic, logs, named) in [
            (Some("abc"), None, "OTEL_EXPORTER_OTLP_TIMEOUT"),
            (None, Some("10001"), "OTEL_EXPORTER_OTLP_LOGS_TIMEOUT"),
            (Some("1500"), Some("0"), "OTEL_EXPORTER_OTLP_LOGS_TIMEOUT"),
        ] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
            if let Some(value) = generic {
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_TIMEOUT, value);
            }
            if let Some(value) = logs {
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_LOGS_TIMEOUT, value);
            }

            let (destination, warnings) = selected(None);

            let case = format!("generic {generic:?}, logs {logs:?}");
            assert_eq!(
                destination.expect("the destination survives").timeout,
                Duration::from_millis(500)
            );
            assert_eq!(warnings.len(), 1, "{case}: {warnings:?}");
            assert!(warnings[0].contains(named), "{case}: {warnings:?}");
            assert!(
                !warnings[0].contains("abc") && !warnings[0].contains("10001"),
                "{warnings:?}"
            );
        }
    }

    #[test]
    fn ignored_generic_otel_headers_warn_once_and_only_when_ignored() {
        // (logs endpoint, generic endpoint, logs headers, generic headers, warns)
        let table = [
            (true, false, false, true, true),
            (false, true, true, true, true),
            (false, true, false, true, false),
            (true, false, true, false, false),
            (true, false, true, true, true),
        ];
        for (logs_endpoint, generic_endpoint, logs_headers, generic_headers, warns) in table {
            let env = lock();
            clear(&env);
            if logs_endpoint {
                env.set(
                    &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
                    "https://logs.example/v1/logs",
                );
            }
            if generic_endpoint {
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
            }
            if logs_headers {
                env.set(ocx_env::OTEL_EXPORTER_OTLP_LOGS_HEADERS.declaration(), "x-logs=1");
            }
            if generic_headers {
                env.set(
                    ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration(),
                    "x-generic=never-printed",
                );
            }

            let (_, warnings) = selected(None);

            let case = format!("{logs_endpoint} {generic_endpoint} {logs_headers} {generic_headers}");
            assert_eq!(warnings.len(), usize::from(warns), "{case}: {warnings:?}");
            if warns {
                assert!(
                    warnings[0].starts_with("telemetry ignores OTEL_EXPORTER_OTLP_HEADERS"),
                    "{warnings:?}"
                );
                assert!(!warnings[0].contains("never-printed"), "{warnings:?}");
            }
        }
    }

    /// The one warning of a run whose destination is unusable, with no value in it.
    fn the_warning(section: Option<TelemetryConfig>, prepare: impl FnOnce(&ocx_env::overrides::EnvLock)) -> String {
        let env = lock();
        clear(&env);
        prepare(&env);
        let (destination, warnings) = selected(section);
        assert!(destination.is_none(), "{warnings:?}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(!warnings[0].contains("never-printed"), "{warnings:?}");
        warnings.into_iter().next().unwrap_or_default()
    }

    /// Each warning says what to change, and a refused header name in a variable is not called malformed.
    #[test]
    fn every_destination_warning_says_what_to_change() {
        let section_endpoint = |file: &mut TelemetryConfig| file.endpoint = Some("https://c.example".to_owned());
        let nothing = |_: &ocx_env::overrides::EnvLock| {};

        for endpoint in [
            "ftp://c.example",
            "http://169.254.169.254/latest",
            "https://user:never-printed@c.example",
        ] {
            assert_eq!(
                the_warning(
                    Some(section_with(|file| file.endpoint = Some(endpoint.to_owned()))),
                    nothing
                ),
                "telemetry sends nothing: [telemetry] endpoint is not usable; use an http or https URL without credentials and not on a link-local or cloud-metadata address, or remove it",
                "endpoint {endpoint}"
            );
        }
        assert_eq!(
            the_warning(
                Some(section_with(|file| {
                    section_endpoint(file);
                    file.headers = headers(&[("x-team", "never\nprinted")]);
                })),
                nothing
            ),
            "telemetry sends nothing: [telemetry] headers has a name or value that cannot be sent; fix or remove it"
        );
        for (value, expected) in [
            (
                "novalue",
                "telemetry is off: OCX_TELEMETRY_HEADERS is malformed; use name=value pairs, or unset it",
            ),
            (
                "host=never-printed",
                "telemetry is off: OCX_TELEMETRY_HEADERS names a header OCX sets itself; remove that pair, or unset it",
            ),
        ] {
            let warning = the_warning(Some(section_with(section_endpoint)), |env| {
                env.set(ocx_env::OCX_TELEMETRY_HEADERS.declaration(), value);
            });
            assert_eq!(warning, expected, "OCX_TELEMETRY_HEADERS={value}");
        }

        for (variable, endpoint) in [
            (&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "not a url"),
            (&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "http://169.254.169.254/latest"),
            (
                &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
                "http://169.254.169.254/v1/logs",
            ),
        ] {
            assert_eq!(
                the_warning(None, |env| env.set(variable, endpoint)),
                format!(
                    "telemetry sends nothing: {} is not usable; use an http or https URL without credentials and not on a link-local or cloud-metadata address, or unset it",
                    variable.name
                ),
                "{endpoint}"
            );
        }
        assert_eq!(
            the_warning(None, |env| {
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_PROTOCOL, "grpc");
            }),
            "telemetry sends nothing: OTEL_EXPORTER_OTLP_PROTOCOL must be http/protobuf; set it to http/protobuf, or unset it"
        );
        for (value, expected) in [
            (
                "novalue",
                "telemetry sends nothing: OTEL_EXPORTER_OTLP_HEADERS is malformed; use name=value pairs, or unset it",
            ),
            (
                "content-type=never-printed",
                "telemetry sends nothing: OTEL_EXPORTER_OTLP_HEADERS names a header OCX sets itself; remove that pair, or unset it",
            ),
        ] {
            let warning = the_warning(None, |env| {
                env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "https://c.example");
                env.set(ocx_env::OTEL_EXPORTER_OTLP_HEADERS.declaration(), value);
            });
            assert_eq!(warning, expected, "OTEL_EXPORTER_OTLP_HEADERS={value}");
        }
    }

    #[test]
    fn link_local_endpoint_is_unusable() {
        for (variable, endpoint) in [
            (&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "http://169.254.169.254/latest"),
            (&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "http://[fe80::1]:4318"),
            (
                &ocx_env::OTEL_EXPORTER_OTLP_LOGS_ENDPOINT,
                "http://169.254.169.254/v1/logs",
            ),
        ] {
            let env = lock();
            clear(&env);
            env.set(variable, endpoint);
            let (destination, warnings) = selected(None);
            assert!(destination.is_none(), "{endpoint}");
            assert_eq!(warnings.len(), 1, "{endpoint}: {warnings:?}");
            assert!(warnings[0].contains(variable.name), "{warnings:?}");
            assert!(!warnings[0].contains("169.254") && !warnings[0].contains("fe80"));
        }
        let env = lock();
        clear(&env);
        let file = section_with(|file| file.endpoint = Some("http://169.254.169.254".to_owned()));
        let (destination, warnings) = selected(Some(file));
        assert!(destination.is_none());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("[telemetry]"), "{warnings:?}");

        // A routable literal stays usable.
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "http://10.0.0.5:4318");
        let (destination, _) = selected(None);
        assert_eq!(
            destination.expect("10.0.0.5 is not link-local").endpoint.as_str(),
            "http://10.0.0.5:4318/v1/logs"
        );
    }
}
