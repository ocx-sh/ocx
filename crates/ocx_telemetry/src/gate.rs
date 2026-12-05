// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The arming gate: whether this run may export at all.

use std::ffi::OsString;

use ocx_config::telemetry::TelemetryConfig;
use ocx_env::BooleanString;
use ocx_env::EnvVar;

use crate::destination::{self, Destination};

/// What armed the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmedBy {
    /// `OCX_TELEMETRY` was truthy.
    Switch,
    /// The merged `[telemetry]` section had `enabled = true`.
    Config,
    /// `OCX_TELEMETRY` was `log`: the payload is printed, never sent.
    Log,
}

/// Why a run does not export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffReason {
    /// `DO_NOT_TRACK` was set to anything but a false spelling.
    DoNotTrack,
    /// `OTEL_SDK_DISABLED` was truthy.
    SdkDisabled,
    /// `OTEL_LOGS_EXPORTER` was `none`.
    LogsExporterNone,
    /// The run is offline.
    Offline,
    /// `OCX_TELEMETRY` was falsy, unrecognised or not UTF-8.
    Switch,
    /// The merged `[telemetry]` section cannot be used. Its warning reaches the user only when the
    /// run asked for export.
    Unusable,
    /// A system-locked section sets `enabled = false`.
    Locked,
    /// Nothing asked for export.
    NotEnabled,
}

/// The gate's verdict.
#[derive(Debug)]
pub enum Decision {
    /// The run does not export.
    Off {
        /// Why not.
        reason: OffReason,
        /// One line per unusable switch or section the gate reached, never carrying a value; the
        /// CLI prints them.
        warnings: Vec<String>,
    },
    /// The run may export; with `Sink::Nowhere` nothing is built, sent or written.
    Armed {
        /// Where the payload goes.
        sink: Sink,
        /// What armed the run.
        armed_by: ArmedBy,
        /// One line per unusable or ignored destination input, never carrying a value; the CLI prints them.
        /// Plaintext headers to a `localhost` name are warned at export time instead, through
        /// `tracing`, once the route and the resolved addresses are known.
        warnings: Vec<String>,
    },
}

/// Where an armed run's payload goes.
#[derive(Debug)]
pub enum Sink {
    /// Sent to a collector.
    Collector(Destination),
    /// Printed on stderr; no destination is read and no socket opens.
    Stderr,
    /// No source named an endpoint: nothing is built, sent or written.
    Nowhere,
}

impl Decision {
    /// The lines the CLI prints once, whichever way the run went.
    pub fn warnings(&self) -> &[String] {
        match self {
            Self::Off { warnings, .. } | Self::Armed { warnings, .. } => warnings,
        }
    }

    /// `true` only when the run emits a payload: armed, and its sink is a collector or stderr.
    pub fn will_record(&self) -> bool {
        matches!(
            self,
            Self::Armed {
                sink: Sink::Collector(_) | Sink::Stderr,
                ..
            }
        )
    }
}

impl ArmedBy {
    /// The spelling the debug audit line uses.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Switch => "OCX_TELEMETRY",
            Self::Config => "[telemetry] enabled",
            Self::Log => "OCX_TELEMETRY=log",
        }
    }
}

impl OffReason {
    /// The spelling the debug audit line uses: the input that turned the run off.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::DoNotTrack => "DO_NOT_TRACK",
            Self::SdkDisabled => "OTEL_SDK_DISABLED",
            Self::LogsExporterNone => "OTEL_LOGS_EXPORTER=none",
            Self::Offline => "offline",
            Self::Switch => "OCX_TELEMETRY",
            Self::Unusable => "unusable [telemetry]",
            Self::Locked => "locked [telemetry]",
            Self::NotEnabled => "not enabled",
        }
    }
}

impl Decision {
    fn off(reason: OffReason) -> Self {
        Self::Off {
            reason,
            warnings: Vec::new(),
        }
    }
}

/// What `OCX_TELEMETRY` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchState {
    /// Unset or empty: defers to the section.
    Unset,
    On,
    /// `log`: arms the run with stderr as its sink.
    Log,
    Off,
    /// Not a boolean spelling, or not UTF-8: off, so a typo never defers to a file that could arm it.
    Invalid,
}

fn classify_switch(value: Option<OsString>) -> SwitchState {
    let Some(value) = value else {
        return SwitchState::Unset;
    };
    let Some(text) = value.to_str() else {
        return SwitchState::Invalid;
    };
    // Same rule as the boolean spellings: case folded, never trimmed.
    if text.eq_ignore_ascii_case("log") {
        return SwitchState::Log;
    }
    match BooleanString::try_from(text) {
        Ok(parsed) if bool::from(parsed) => SwitchState::On,
        Ok(_) => SwitchState::Off,
        Err(_) => SwitchState::Invalid,
    }
}

fn read_switch() -> SwitchState {
    classify_switch(ocx_env::OCX_TELEMETRY.get_os())
}

/// Whether `var` holds one of ocx's truthy spellings; anything else, unrecognised included, is not.
// Wider than the OpenTelemetry spec's `true`-only opt-out on purpose: it errs toward off.
pub(crate) fn truthy(var: &'static EnvVar) -> bool {
    var.get_os()
        .and_then(|value| value.to_str().and_then(|text| BooleanString::try_from(text).ok()))
        .is_some_and(bool::from)
}

/// Whether `var` is set to something that is neither a truthy nor a falsy spelling, and so is ignored.
fn unrecognised(var: &'static EnvVar) -> bool {
    var.get_os().is_some_and(|value| {
        value
            .to_str()
            .and_then(|text| BooleanString::try_from(text).ok())
            .is_none()
    })
}

/// `OTEL_LOGS_EXPORTER=none`. Any other value is ignored, which is worth one debug line: an operator
/// who set `otlp` expects ocx to follow it.
fn logs_exporter_is_none() -> bool {
    match ocx_env::OTEL_LOGS_EXPORTER.get() {
        Some(exporter) if exporter.eq_ignore_ascii_case("none") => true,
        Some(exporter) => {
            tracing::debug!(target: "ocx_telemetry", %exporter, "OTEL_LOGS_EXPORTER is not none: ignored");
            false
        }
        None => false,
    }
}

/// What `DO_NOT_TRACK` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoNotTrack {
    /// Unset, or empty after trimming.
    Absent,
    False,
    OptOut,
    /// Not a boolean spelling, or not UTF-8: an opt-out, because the variable is a cross-tool
    /// consent signal and a malformed one is safer read as "do not track".
    OptOutUnrecognised,
}

fn classify_do_not_track(value: Option<OsString>) -> DoNotTrack {
    let Some(value) = value else {
        return DoNotTrack::Absent;
    };
    let Some(text) = value.to_str() else {
        return DoNotTrack::OptOutUnrecognised;
    };
    let text = text.trim();
    if text.is_empty() {
        return DoNotTrack::Absent;
    }
    match BooleanString::try_from(text) {
        Ok(parsed) if bool::from(parsed) => DoNotTrack::OptOut,
        Ok(_) => DoNotTrack::False,
        Err(_) => DoNotTrack::OptOutUnrecognised,
    }
}

fn do_not_track() -> DoNotTrack {
    classify_do_not_track(ocx_env::DO_NOT_TRACK.get_os())
}

/// The first opt-out that applies, with the warning it owes; nothing after it is read.
///
/// An unrecognised `DO_NOT_TRACK` warns only when the run asked for export, so a never-armed user
/// is not told about a variable other tools set. A run that asked for the `log` preview is told
/// once why it prints nothing.
fn opt_out(section: Option<&TelemetryConfig>, offline: bool) -> Option<Decision> {
    let (reason, mut warnings) = match do_not_track() {
        DoNotTrack::OptOut => (OffReason::DoNotTrack, Vec::new()),
        DoNotTrack::OptOutUnrecognised => {
            // An explicit off or an invalid switch asks for nothing, so it stays silent; the switch typo goes unreported while the opt-out wins.
            let asked = match read_switch() {
                SwitchState::On | SwitchState::Log => true,
                SwitchState::Unset => section.is_some_and(|section| section.enabled == Some(true)),
                SwitchState::Off | SwitchState::Invalid => false,
            };
            let warnings = if asked {
                vec![format!(
                    "telemetry is off: {} is set to a value that is not a boolean; it is read as an opt-out",
                    ocx_env::DO_NOT_TRACK.name
                )]
            } else {
                Vec::new()
            };
            (OffReason::DoNotTrack, warnings)
        }
        DoNotTrack::Absent | DoNotTrack::False => {
            let reason = if truthy(&ocx_env::OTEL_SDK_DISABLED) {
                OffReason::SdkDisabled
            } else if logs_exporter_is_none() {
                OffReason::LogsExporterNone
            } else if offline {
                OffReason::Offline
            } else {
                return None;
            };
            (reason, Vec::new())
        }
    };
    if warnings.is_empty() && read_switch() == SwitchState::Log {
        warnings.push(preview_notice(reason));
    }
    Some(Decision::Off { reason, warnings })
}

/// The line a `log` run owes when `reason` turns it off: a preview that prints nothing looks like a
/// broken preview. Names the source, never a value.
fn preview_notice(reason: OffReason) -> String {
    let cause = match reason {
        OffReason::DoNotTrack => format!("{} is set", ocx_env::DO_NOT_TRACK.name),
        OffReason::SdkDisabled => format!("{} is set", ocx_env::OTEL_SDK_DISABLED.name),
        OffReason::LogsExporterNone => format!("{} is none", ocx_env::OTEL_LOGS_EXPORTER.name),
        OffReason::Offline => "the run is offline".to_owned(),
        OffReason::Locked => "a system-locked [telemetry] section sets enabled = false".to_owned(),
        other => other.label().to_owned(),
    };
    format!("telemetry is off: {cause}, so OCX_TELEMETRY=log prints nothing")
}

/// The outcome of [`precheck`]: a decision already settled, or a run that wants to export.
#[derive(Debug)]
pub enum Precheck {
    /// Off whatever the destination would be; nothing more to read.
    Settled(Decision),
    /// Wants to export and still needs [`select_destination`].
    Armed(ArmedBy),
}

/// The part of the arming decision that reads no secret.
///
/// A caller that keeps secret reads off the async runtime runs this inline, and hops to the blocking
/// pool only for [`Precheck::Armed`], so a run without telemetry pays no thread hop.
pub fn precheck(section: Option<&TelemetryConfig>, offline: bool) -> Precheck {
    if let Some(decision) = opt_out(section, offline) {
        return Precheck::Settled(decision);
    }
    let switch = read_switch();
    match switch {
        SwitchState::Off => return Precheck::Settled(Decision::off(OffReason::Switch)),
        SwitchState::Invalid => {
            return Precheck::Settled(Decision::Off {
                reason: OffReason::Switch,
                warnings: vec![format!(
                    "telemetry is off: {} is not a recognised value; set it to true, false or log, or unset it",
                    ocx_env::OCX_TELEMETRY.name
                )],
            });
        }
        SwitchState::On | SwitchState::Log | SwitchState::Unset => {}
    }
    if let Some(section) = section {
        if !section.is_usable() {
            let message = format!(
                "telemetry is off: [telemetry] in {} has an invalid {} value",
                section.unusable_origin().unwrap_or("a config layer"),
                section.unusable_key().unwrap_or("value"),
            );
            let asked = matches!(switch, SwitchState::On | SwitchState::Log)
                || section.enabled == Some(true)
                || section.enabled_unreadable();
            let warnings = if asked {
                vec![format!("{message}; fix or remove it")]
            } else {
                tracing::debug!(target: "ocx_telemetry", "{message}");
                Vec::new()
            };
            return Precheck::Settled(Decision::Off {
                reason: OffReason::Unusable,
                warnings,
            });
        }
        if section.system_locked && section.enabled == Some(false) {
            let warnings = if switch == SwitchState::Log {
                vec![preview_notice(OffReason::Locked)]
            } else {
                Vec::new()
            };
            return Precheck::Settled(Decision::Off {
                reason: OffReason::Locked,
                warnings,
            });
        }
    }
    match switch {
        SwitchState::On => Precheck::Armed(ArmedBy::Switch),
        SwitchState::Log => Precheck::Armed(ArmedBy::Log),
        _ if section.is_some_and(|section| section.enabled == Some(true)) => Precheck::Armed(ArmedBy::Config),
        _ => Precheck::Settled(Decision::off(OffReason::NotEnabled)),
    }
}

/// The armed decision for a run [`precheck`] let through: resolves the destination, which reads the
/// headers secret and so may block on a `file://` reference.
pub fn select_destination(section: Option<&TelemetryConfig>, armed_by: ArmedBy) -> Decision {
    // `log` names no destination, so none of the endpoint inputs is read, warned about or resolved.
    let (sink, mut warnings) = if armed_by == ArmedBy::Log {
        (Sink::Stderr, Vec::new())
    } else {
        let (destination, warnings) = destination::select(section);
        (destination.map_or(Sink::Nowhere, Sink::Collector), warnings)
    };
    if unrecognised(&ocx_env::OTEL_SDK_DISABLED) {
        warnings.push(format!(
            "telemetry ignores {}: it is not a boolean; set it to true to turn telemetry off, or unset it",
            ocx_env::OTEL_SDK_DISABLED.name
        ));
    }
    Decision::Armed {
        sink,
        armed_by,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ocx_env::overrides::lock;

    use super::*;
    use crate::testing::{clear, headers, section_with};

    /// The whole gate in one call, for the truth table. The CLI composes [`precheck`] and
    /// [`select_destination`] itself, with the secret read off the runtime.
    ///
    /// Reads only `ocx_env` and constructs nothing: the first matching row wins, opt-outs before the
    /// switch before the section. After an opt-out or an explicit off nothing more is read; only a
    /// `log` run and an unrecognised `DO_NOT_TRACK` warn there. An invalid switch warns whenever it is
    /// reached. An unusable section always turns the run off, but warns only when the run asked for
    /// export: `OCX_TELEMETRY` truthy, `enabled = true` in the merged section, or an `enabled` value too
    /// broken to read. Anyone else gets a debug line, so a stray shared key never prints on such a run.
    fn decide(section: Option<&TelemetryConfig>, offline: bool) -> Decision {
        match precheck(section, offline) {
            Precheck::Armed(armed_by) => select_destination(section, armed_by),
            Precheck::Settled(decision) => decision,
        }
    }

    // ── the arming table ─────────────────────────────────────────────────────

    #[derive(Debug, PartialEq, Eq)]
    enum Verdict {
        Off(OffReason),
        Armed(ArmedBy),
    }

    fn verdict(decision: &Decision) -> Verdict {
        match decision {
            Decision::Off { reason, .. } => Verdict::Off(*reason),
            Decision::Armed { armed_by, .. } => Verdict::Armed(*armed_by),
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum Switch {
        Unset,
        On,
        Log,
        Off,
        Invalid,
    }

    #[derive(Clone, Copy, Debug)]
    enum OptOut {
        None,
        DoNotTrack,
        SdkDisabled,
        LogsExporterNone,
        Offline,
    }

    #[derive(Clone, Copy, Debug)]
    enum Section {
        Absent,
        EnabledTrue,
        EnabledFalse,
        LockedFalse,
        LockedTrue,
        LockedUnset,
        Unusable,
    }

    fn section(kind: Section) -> Option<TelemetryConfig> {
        if matches!(kind, Section::Absent) {
            return None;
        }
        Some(section_with(|section| match kind {
            Section::Absent => {}
            Section::EnabledTrue => section.enabled = Some(true),
            Section::EnabledFalse => section.enabled = Some(false),
            Section::LockedFalse => {
                section.enabled = Some(false);
                section.lock_as_system();
            }
            Section::LockedTrue => {
                section.enabled = Some(true);
                section.lock_as_system();
            }
            Section::LockedUnset => section.lock_as_system(),
            Section::Unusable => {
                section.enabled = Some(true);
                section.mark_unusable("timeout", "/etc/ocx/config.toml");
            }
        }))
    }

    /// The first matching row of the arming table, written from the table and not from the gate.
    fn expected(switch: Switch, opt_out: OptOut, kind: Section) -> Verdict {
        match opt_out {
            OptOut::DoNotTrack => return Verdict::Off(OffReason::DoNotTrack),
            OptOut::SdkDisabled => return Verdict::Off(OffReason::SdkDisabled),
            OptOut::LogsExporterNone => return Verdict::Off(OffReason::LogsExporterNone),
            OptOut::Offline => return Verdict::Off(OffReason::Offline),
            OptOut::None => {}
        }
        match switch {
            Switch::Off | Switch::Invalid => return Verdict::Off(OffReason::Switch),
            Switch::On | Switch::Log | Switch::Unset => {}
        }
        match kind {
            Section::Unusable => return Verdict::Off(OffReason::Unusable),
            Section::LockedFalse => return Verdict::Off(OffReason::Locked),
            _ => {}
        }
        match (switch, kind) {
            (Switch::On, _) => Verdict::Armed(ArmedBy::Switch),
            (Switch::Log, _) => Verdict::Armed(ArmedBy::Log),
            (_, Section::EnabledTrue | Section::LockedTrue) => Verdict::Armed(ArmedBy::Config),
            _ => Verdict::Off(OffReason::NotEnabled),
        }
    }

    #[test]
    fn a_decision_answers_for_its_warnings_and_whether_it_will_record() {
        let off = Decision::Off {
            reason: OffReason::Offline,
            warnings: vec!["one".to_owned()],
        };
        assert_eq!(off.warnings(), ["one".to_owned()]);
        assert!(!off.will_record());

        let armed = |sink| Decision::Armed {
            sink,
            armed_by: ArmedBy::Switch,
            warnings: vec!["two".to_owned()],
        };
        let silent = armed(Sink::Nowhere);
        assert_eq!(silent.warnings(), ["two".to_owned()]);
        assert!(!silent.will_record(), "armed without a destination records nothing");
        assert!(
            armed(Sink::Collector(crate::testing::destination(
                "https://collector.example/v1/logs",
                Duration::from_secs(1)
            )))
            .will_record()
        );
        assert!(
            armed(Sink::Stderr).will_record(),
            "log mode records packages to print them"
        );
    }

    #[test]
    fn gate_truth_table() {
        let switches = [Switch::Unset, Switch::On, Switch::Log, Switch::Off, Switch::Invalid];
        let opt_outs = [
            OptOut::None,
            OptOut::DoNotTrack,
            OptOut::SdkDisabled,
            OptOut::LogsExporterNone,
            OptOut::Offline,
        ];
        let sections = [
            Section::Absent,
            Section::EnabledTrue,
            Section::EnabledFalse,
            Section::LockedFalse,
            Section::LockedTrue,
            Section::LockedUnset,
            Section::Unusable,
        ];
        let mut cases = 0;
        for switch in switches {
            for opt_out in opt_outs {
                for kind in sections {
                    let env = lock();
                    clear(&env);
                    match switch {
                        Switch::Unset => {}
                        Switch::On => env.set(&ocx_env::OCX_TELEMETRY, "1"),
                        Switch::Log => env.set(&ocx_env::OCX_TELEMETRY, "log"),
                        Switch::Off => env.set(&ocx_env::OCX_TELEMETRY, "off"),
                        Switch::Invalid => env.set(&ocx_env::OCX_TELEMETRY, "maybe"),
                    }
                    match opt_out {
                        OptOut::DoNotTrack => env.set(&ocx_env::DO_NOT_TRACK, "1"),
                        OptOut::SdkDisabled => env.set(&ocx_env::OTEL_SDK_DISABLED, "true"),
                        OptOut::LogsExporterNone => env.set(&ocx_env::OTEL_LOGS_EXPORTER, "NONE"),
                        OptOut::None | OptOut::Offline => {}
                    }
                    let decision = decide(section(kind).as_ref(), matches!(opt_out, OptOut::Offline));
                    assert_eq!(
                        verdict(&decision),
                        expected(switch, opt_out, kind),
                        "switch {switch:?}, opt-out {opt_out:?}, section {kind:?}"
                    );
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 175, "the table must cover every combination");
    }

    // ── the destination table ────────────────────────────────────────────────

    /// Armed by the switch with `section` merged, returning the destination and the warnings.
    fn armed(section: Option<TelemetryConfig>) -> (Option<Destination>, Vec<String>) {
        match decide(section.as_ref(), false) {
            Decision::Armed {
                sink: Sink::Collector(destination),
                warnings,
                ..
            } => (Some(destination), warnings),
            Decision::Armed { warnings, .. } => (None, warnings),
            Decision::Off { reason, .. } => panic!("the run must be armed, was off: {reason:?}"),
        }
    }

    #[test]
    fn plaintext_header_warning_reaches_the_decision() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "1");
        let plain = section_with(|file| {
            file.endpoint = Some("http://collector.internal:4318".to_owned());
            file.headers = headers(&[("authorization", "never-printed-token")]);
        });
        let (destination, warnings) = armed(Some(plain));
        assert!(destination.is_some());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("plain http"), "{warnings:?}");
        assert!(
            warnings[0].ends_with("use an https endpoint or remove the headers"),
            "{warnings:?}"
        );
        assert!(!warnings[0].contains("never-printed-token"), "{warnings:?}");

        let tls = section_with(|file| {
            file.endpoint = Some("https://collector.internal:4318".to_owned());
            file.headers = headers(&[("authorization", "never-printed-token")]);
        });
        let (_, warnings) = armed(Some(tls));
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    // ── the switch and the warning rule ──────────────────────────────────────

    #[test]
    fn switch_grammar() {
        let table = [
            ("", SwitchState::Unset),
            ("1", SwitchState::On),
            ("TRUE", SwitchState::On),
            ("Yes", SwitchState::On),
            ("on", SwitchState::On),
            ("0", SwitchState::Off),
            ("False", SwitchState::Off),
            ("no", SwitchState::Off),
            ("off", SwitchState::Off),
            ("log", SwitchState::Log),
            ("LOG", SwitchState::Log),
            (" log ", SwitchState::Invalid),
            ("logs", SwitchState::Invalid),
            ("2", SwitchState::Invalid),
            ("enable", SwitchState::Invalid),
        ];
        for (value, expected) in table {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, value);
            assert_eq!(read_switch(), expected, "OCX_TELEMETRY={value:?}");
        }
        let env = lock();
        clear(&env);
        assert_eq!(read_switch(), SwitchState::Unset, "unset");
        drop(env);

        // The override seam carries `String`, so a value that is not UTF-8 reaches the classifier directly.
        #[cfg(unix)]
        let not_utf8 = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff, 0xfe]);
        #[cfg(windows)]
        let not_utf8 = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
        assert_eq!(classify_switch(Some(not_utf8)), SwitchState::Invalid);
    }

    fn warnings_of(decision: &Decision) -> &[String] {
        match decision {
            Decision::Off { warnings, .. } | Decision::Armed { warnings, .. } => warnings,
        }
    }

    #[test]
    fn a_warning_names_its_input_and_only_when_the_gate_reaches_it() {
        let env = lock();
        clear(&env);

        // An invalid switch warns by name and never shows the value.
        env.set(&ocx_env::OCX_TELEMETRY, "maybe");
        let decision = decide(None, false);
        assert!(matches!(
            decision,
            Decision::Off {
                reason: OffReason::Switch,
                ..
            }
        ));
        assert_eq!(warnings_of(&decision).len(), 1);
        assert!(warnings_of(&decision)[0].contains("OCX_TELEMETRY"));
        assert!(!warnings_of(&decision)[0].contains("maybe"));
        assert_eq!(warnings_of(&decision)[0], SWITCH_WARNING);

        // An opt-out ahead of the switch reads nothing further, so nothing warns.
        env.set(&ocx_env::DO_NOT_TRACK, "1");
        assert!(warnings_of(&unusable_section_decision()).is_empty());
        env.remove(&ocx_env::DO_NOT_TRACK);

        // An explicit off is not a typo.
        env.set(&ocx_env::OCX_TELEMETRY, "off");
        assert!(warnings_of(&unusable_section_decision()).is_empty());

        // An unusable section that asked for export (`enabled = true`) warns with its origin and
        // key, with or without the switch.
        for switch in [None, Some("1")] {
            match switch {
                Some(value) => env.set(&ocx_env::OCX_TELEMETRY, value),
                None => env.remove(&ocx_env::OCX_TELEMETRY),
            }
            let decision = decide(section(Section::Unusable).as_ref(), false);
            assert!(matches!(
                decision,
                Decision::Off {
                    reason: OffReason::Unusable,
                    ..
                }
            ));
            assert_eq!(warnings_of(&decision).len(), 1, "switch {switch:?}");
            assert_eq!(
                warnings_of(&decision)[0],
                "telemetry is off: [telemetry] in /etc/ocx/config.toml has an invalid timeout value; fix or remove it"
            );
        }
    }

    fn unusable_section_decision() -> Decision {
        decide(section(Section::Unusable).as_ref(), false)
    }

    #[test]
    fn opt_outs_are_wider_than_the_opentelemetry_spelling_and_exact_about_the_rest() {
        for value in ["1", "y", "YES", "On", "true"] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, "1");
            env.set(&ocx_env::OTEL_SDK_DISABLED, value);
            assert!(
                matches!(
                    decide(None, false),
                    Decision::Off {
                        reason: OffReason::SdkDisabled,
                        ..
                    }
                ),
                "{value}"
            );
        }
        // Not a boolean, or a falsy spelling: not an opt-out, and `OTEL_LOGS_EXPORTER` other than `none` is ignored.
        for value in ["", "0", "no", "maybe", "2"] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, "1");
            env.set(&ocx_env::OTEL_SDK_DISABLED, value);
            env.set(&ocx_env::OTEL_LOGS_EXPORTER, "otlp");
            assert!(matches!(decide(None, false), Decision::Armed { .. }), "{value:?}");
        }
    }

    const SWITCH_WARNING: &str =
        "telemetry is off: OCX_TELEMETRY is not a recognised value; set it to true, false or log, or unset it";

    const DNT_WARNING: &str =
        "telemetry is off: DO_NOT_TRACK is set to a value that is not a boolean; it is read as an opt-out";

    #[test]
    fn do_not_track_grammar() {
        // (value, state). The state is read after trimming, so a padded spelling is still that spelling.
        let table = [
            ("", DoNotTrack::Absent),
            ("   ", DoNotTrack::Absent),
            ("0", DoNotTrack::False),
            ("false", DoNotTrack::False),
            ("n", DoNotTrack::False),
            (" no ", DoNotTrack::False),
            ("1", DoNotTrack::OptOut),
            (" 1 ", DoNotTrack::OptOut),
            ("TRUE", DoNotTrack::OptOut),
            ("2", DoNotTrack::OptOutUnrecognised),
            ("banana", DoNotTrack::OptOutUnrecognised),
        ];
        for (value, expected) in table {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::DO_NOT_TRACK, value);
            assert_eq!(do_not_track(), expected, "DO_NOT_TRACK={value:?}");
        }
        let env = lock();
        clear(&env);
        assert_eq!(do_not_track(), DoNotTrack::Absent, "unset");
        drop(env);

        // The override seam carries `String`, so a value that is not UTF-8 reaches the classifier directly.
        #[cfg(unix)]
        let not_utf8 = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff, 0xfe]);
        #[cfg(windows)]
        let not_utf8 = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
        assert_eq!(classify_do_not_track(Some(not_utf8)), DoNotTrack::OptOutUnrecognised);
    }

    #[test]
    fn a_do_not_track_value_that_is_not_clearly_false_turns_the_run_off() {
        for value in ["2", " 1 ", "TRUE", "banana"] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, "1");
            env.set(&ocx_env::DO_NOT_TRACK, value);
            assert_eq!(
                verdict(&decide(None, false)),
                Verdict::Off(OffReason::DoNotTrack),
                "{value:?}"
            );
        }
        for value in ["0", "false", "n", "", "   "] {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, "1");
            env.set(&ocx_env::DO_NOT_TRACK, value);
            assert!(matches!(decide(None, false), Decision::Armed { .. }), "{value:?}");
        }
    }

    #[test]
    fn an_unrecognised_do_not_track_warns_once_only_when_the_run_asked_for_export() {
        let enabled = |enabled| section_with(|section| section.enabled = enabled);
        // (OCX_TELEMETRY, section, warns)
        let table = [
            (None, None, false),
            (None, Some(enabled(None)), false),
            (None, Some(enabled(Some(false))), false),
            (Some("0"), None, false),
            // An explicit off is an opinion: the file's `enabled = true` is not what asked.
            (Some("0"), Some(enabled(Some(true))), false),
            // An invalid switch asks for nothing either: no warning, and its own typo goes unreported while the opt-out wins.
            (Some("maybe"), Some(enabled(Some(true))), false),
            (Some("1"), None, true),
            (None, Some(enabled(Some(true))), true),
        ];
        for (switch, section, warns) in table {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::DO_NOT_TRACK, "banana");
            if let Some(value) = switch {
                env.set(&ocx_env::OCX_TELEMETRY, value);
            }

            let decision = decide(section.as_ref(), false);

            let case = format!(
                "switch {switch:?}, section enabled {:?}",
                section.as_ref().map(|s| s.enabled)
            );
            assert_eq!(verdict(&decision), Verdict::Off(OffReason::DoNotTrack), "{case}");
            assert_eq!(warnings_of(&decision).len(), usize::from(warns), "{case}");
            if warns {
                assert_eq!(warnings_of(&decision)[0], DNT_WARNING, "{case}");
                assert!(!warnings_of(&decision)[0].contains("banana"), "{case}");
            }
        }
    }

    #[test]
    fn a_recognised_do_not_track_opt_out_never_warns() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "1");
        env.set(&ocx_env::DO_NOT_TRACK, " 1 ");
        assert!(warnings_of(&decide(None, false)).is_empty());
    }

    #[test]
    fn an_unusable_section_warns_only_when_the_run_asked_for_export() {
        // (OCX_TELEMETRY, `enabled`, the key that is broken, warns)
        let table = [
            (None, None, "timeout", false),
            (None, Some(false), "timeout", false),
            (Some("1"), None, "timeout", true),
            (Some("1"), Some(false), "timeout", true),
            (None, Some(true), "headers", true),
            (None, None, "enabled", true),
            (Some("1"), None, "enabled", true),
        ];
        for (switch, enabled, key, warns) in table {
            let env = lock();
            clear(&env);
            if let Some(value) = switch {
                env.set(&ocx_env::OCX_TELEMETRY, value);
            }
            let broken = section_with(|section| {
                section.enabled = enabled;
                section.mark_unusable(key, "/etc/ocx/config.toml");
            });

            let decision = decide(Some(&broken), false);

            let case = format!("switch {switch:?}, enabled {enabled:?}, broken {key}");
            assert_eq!(verdict(&decision), Verdict::Off(OffReason::Unusable), "{case}");
            assert_eq!(warnings_of(&decision).len(), usize::from(warns), "{case}");
            if warns {
                assert_eq!(
                    warnings_of(&decision)[0],
                    format!(
                        "telemetry is off: [telemetry] in /etc/ocx/config.toml has an invalid {key} value; fix or remove it"
                    ),
                    "{case}"
                );
            }
        }
    }

    /// A refused or malformed `[telemetry.headers]` name in a real TOML file turns the run off at
    /// the gate, with the one invalid-`headers` warning, before any destination is read.
    #[test]
    fn a_refused_or_malformed_config_header_reads_as_one_invalid_headers_warning() {
        for name in ["host", "bad name"] {
            let env = lock();
            clear(&env);
            let file: ocx_config::Config = toml::from_str(&format!(
                "[telemetry]\nenabled = true\nendpoint = \"https://c.example\"\n[telemetry.headers]\n\"{name}\" = \"never-printed\"\n"
            ))
            .expect("the file parses whatever [telemetry] holds");
            let mut section = file.telemetry.expect("the section is present");
            section.stamp_origin("/etc/ocx/config.toml");

            let decision = decide(Some(&section), false);

            assert_eq!(verdict(&decision), Verdict::Off(OffReason::Unusable), "{name}");
            assert_eq!(
                warnings_of(&decision),
                [
                    "telemetry is off: [telemetry] in /etc/ocx/config.toml has an invalid headers value; fix or remove it"
                ],
                "{name}"
            );
        }
    }

    // Two layers: the first has an unreadable `enabled`, the later one a different bad key. The
    // merged section names the later key, but whether the run wanted telemetry is still unknown.
    #[test]
    fn an_unreadable_enabled_in_an_earlier_layer_still_warns() {
        let env = lock();
        clear(&env);
        let mut merged = TelemetryConfig::default();
        let mut earlier = TelemetryConfig::default();
        earlier.mark_unusable("enabled", "/etc/ocx/config.toml");
        let mut later = TelemetryConfig::default();
        later.mark_unusable("timeout", "/home/u/config.toml");
        merged.merge(earlier);
        merged.merge(later);

        let decision = decide(Some(&merged), false);

        assert_eq!(verdict(&decision), Verdict::Off(OffReason::Unusable));
        assert_eq!(
            warnings_of(&decision),
            ["telemetry is off: [telemetry] in /home/u/config.toml has an invalid timeout value; fix or remove it"]
        );
    }

    #[test]
    fn an_unrecognised_sdk_disabled_warns_once_on_an_armed_run() {
        // (OTEL_SDK_DISABLED, OCX_TELEMETRY, warns)
        let table = [
            ("maybe", "1", true),
            ("2", "1", true),
            ("false", "1", false),
            ("0", "1", false),
            ("no", "1", false),
            ("maybe", "off", false),
        ];
        for (disabled, switch, warns) in table {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, switch);
            env.set(&ocx_env::OTEL_SDK_DISABLED, disabled);

            let decision = decide(None, false);

            let case = format!("OTEL_SDK_DISABLED={disabled:?}, OCX_TELEMETRY={switch:?}");
            assert_eq!(warnings_of(&decision).len(), usize::from(warns), "{case}");
            if warns {
                assert!(matches!(decision, Decision::Armed { .. }), "{case}");
                assert!(warnings_of(&decision)[0].starts_with("telemetry ignores OTEL_SDK_DISABLED"));
                assert!(!warnings_of(&decision)[0].contains(disabled), "{case}");
            }
        }
    }

    // ── OCX_TELEMETRY=log ────────────────────────────────────────────────────

    #[test]
    fn log_arms_the_stderr_sink_and_reads_no_destination() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "log");
        env.set(&ocx_env::OTEL_EXPORTER_OTLP_ENDPOINT, "ftp://collector.example");
        let configured = section_with(|file| file.endpoint = Some("ftp://other.example".to_owned()));

        let decision = decide(Some(&configured), false);

        assert!(
            matches!(
                decision,
                Decision::Armed {
                    sink: Sink::Stderr,
                    armed_by: ArmedBy::Log,
                    ..
                }
            ),
            "{decision:?}"
        );
        assert!(decision.warnings().is_empty(), "{:?}", decision.warnings());

        // The control: the same inputs under `1` do read the destination, and say so.
        env.set(&ocx_env::OCX_TELEMETRY, "1");
        let control = decide(Some(&configured), false);
        assert!(
            !control.warnings().is_empty(),
            "the endpoint inputs must warn when read"
        );
    }

    #[test]
    fn log_yields_to_every_opt_out_and_a_locked_off() {
        let opt_outs = [
            (OptOut::DoNotTrack, OffReason::DoNotTrack),
            (OptOut::SdkDisabled, OffReason::SdkDisabled),
            (OptOut::LogsExporterNone, OffReason::LogsExporterNone),
            (OptOut::Offline, OffReason::Offline),
        ];
        for (opt_out, reason) in opt_outs {
            let env = lock();
            clear(&env);
            env.set(&ocx_env::OCX_TELEMETRY, "log");
            match opt_out {
                OptOut::DoNotTrack => env.set(&ocx_env::DO_NOT_TRACK, "1"),
                OptOut::SdkDisabled => env.set(&ocx_env::OTEL_SDK_DISABLED, "true"),
                OptOut::LogsExporterNone => env.set(&ocx_env::OTEL_LOGS_EXPORTER, "none"),
                OptOut::None | OptOut::Offline => {}
            }
            let decision = decide(None, matches!(opt_out, OptOut::Offline));
            assert_eq!(verdict(&decision), Verdict::Off(reason), "{opt_out:?}");
        }
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "log");
        let locked = section(Section::LockedFalse);
        assert_eq!(
            verdict(&decide(locked.as_ref(), false)),
            Verdict::Off(OffReason::Locked)
        );
    }

    #[test]
    fn log_with_an_unusable_section_is_off_with_a_warning() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "log");

        let decision = decide(section(Section::Unusable).as_ref(), false);

        assert_eq!(verdict(&decision), Verdict::Off(OffReason::Unusable));
        assert_eq!(
            decision.warnings(),
            ["telemetry is off: [telemetry] in /etc/ocx/config.toml has an invalid timeout value; fix or remove it"]
        );
    }

    #[test]
    fn an_unrecognised_do_not_track_warns_under_log() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "log");
        env.set(&ocx_env::DO_NOT_TRACK, "banana");

        let decision = decide(None, false);

        assert_eq!(verdict(&decision), Verdict::Off(OffReason::DoNotTrack));
        assert_eq!(decision.warnings(), [DNT_WARNING]);
    }

    /// Under `log` a source that turns the run off owes one line saying why nothing prints; the
    /// same source under `1` stays silent, and the line never carries a value.
    #[test]
    fn log_under_an_opt_out_says_once_why_it_prints_nothing() {
        let rows = [
            (OptOut::DoNotTrack, "DO_NOT_TRACK is set"),
            (OptOut::SdkDisabled, "OTEL_SDK_DISABLED is set"),
            (OptOut::LogsExporterNone, "OTEL_LOGS_EXPORTER is none"),
            (OptOut::Offline, "the run is offline"),
        ];
        for (opt_out, cause) in rows {
            for (switch, notice) in [("log", true), ("1", false)] {
                let env = lock();
                clear(&env);
                env.set(&ocx_env::OCX_TELEMETRY, switch);
                match opt_out {
                    OptOut::DoNotTrack => env.set(&ocx_env::DO_NOT_TRACK, "1"),
                    OptOut::SdkDisabled => env.set(&ocx_env::OTEL_SDK_DISABLED, "true"),
                    OptOut::LogsExporterNone => env.set(&ocx_env::OTEL_LOGS_EXPORTER, "none"),
                    OptOut::None | OptOut::Offline => {}
                }

                let decision = decide(None, matches!(opt_out, OptOut::Offline));

                let case = format!("{opt_out:?} under OCX_TELEMETRY={switch}");
                if notice {
                    assert_eq!(
                        decision.warnings(),
                        [format!(
                            "telemetry is off: {cause}, so OCX_TELEMETRY=log prints nothing"
                        )],
                        "{case}"
                    );
                } else {
                    assert!(decision.warnings().is_empty(), "{case}: {:?}", decision.warnings());
                }
            }
        }
    }

    #[test]
    fn log_under_a_locked_off_says_once_why_it_prints_nothing() {
        let env = lock();
        clear(&env);
        let locked = section(Section::LockedFalse);

        env.set(&ocx_env::OCX_TELEMETRY, "log");
        let decision = decide(locked.as_ref(), false);
        assert_eq!(verdict(&decision), Verdict::Off(OffReason::Locked));
        assert_eq!(
            decision.warnings(),
            [
                "telemetry is off: a system-locked [telemetry] section sets enabled = false, so OCX_TELEMETRY=log prints nothing"
            ]
        );

        // Without `log` nothing asked, so nothing is said.
        env.set(&ocx_env::OCX_TELEMETRY, "1");
        assert!(decide(locked.as_ref(), false).warnings().is_empty());
        env.remove(&ocx_env::OCX_TELEMETRY);
        assert!(decide(locked.as_ref(), false).warnings().is_empty());
    }

    #[test]
    fn every_declared_ocx_telemetry_choice_is_a_valid_switch() {
        let ocx_env::EnvValue::Choice(choices) = ocx_env::OCX_TELEMETRY.value else {
            panic!("OCX_TELEMETRY declares a choice list");
        };
        for choice in choices {
            assert_ne!(
                classify_switch(Some((*choice).into())),
                SwitchState::Invalid,
                "{choice} is declared but the gate refuses it"
            );
        }
    }

    #[test]
    fn log_keeps_the_sdk_disabled_typo_warning() {
        let env = lock();
        clear(&env);
        env.set(&ocx_env::OCX_TELEMETRY, "log");
        env.set(&ocx_env::OTEL_SDK_DISABLED, "maybe");

        let decision = decide(None, false);

        assert!(
            matches!(decision, Decision::Armed { sink: Sink::Stderr, .. }),
            "{decision:?}"
        );
        assert_eq!(decision.warnings().len(), 1);
        assert!(decision.warnings()[0].starts_with("telemetry ignores OTEL_SDK_DISABLED"));
    }

    // ── destination inputs ───────────────────────────────────────────────────

    #[test]
    fn secret_variable_is_never_readable_through_get() {
        let env = lock();
        clear(&env);
        env.set(ocx_env::OCX_TELEMETRY_HEADERS.declaration(), "authorization=hunter2");
        let declaration = ocx_env::OCX_TELEMETRY_HEADERS.declaration();
        assert!(declaration.get().is_none());
        assert!(declaration.get_raw().is_none());
        assert!(declaration.get_os().is_none());
        let sensitive = ocx_env::OCX_TELEMETRY_HEADERS
            .get()
            .expect("a literal never fails to resolve")
            .expect("the secret reader sees it");
        assert!(!format!("{sensitive:?}").contains("hunter2"));
    }
}
