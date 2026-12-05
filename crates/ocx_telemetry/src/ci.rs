// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! CI provider detection from the environment.

use ocx_env::EnvVar;
use serde_json::Value;

use crate::gate::truthy;
use crate::keys;

/// The CI system a process runs in. The set is open: a new provider is a new variant and a new
/// arm in [`CiEnvironment::from_env`], and `other` stays the answer for an unnamed one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiProvider {
    Github,
    Gitlab,
    Buildkite,
    Circleci,
    Azure,
    Jenkins,
    Other,
}

impl CiProvider {
    /// The `sh.ocx.ci.provider` value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Buildkite => "buildkite",
            Self::Circleci => "circleci",
            Self::Azure => "azure",
            Self::Jenkins => "jenkins",
            Self::Other => "other",
        }
    }
}

/// The CI identity of this process, resolved once from the environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CiEnvironment {
    /// The detected provider; `None` outside CI.
    pub provider: Option<CiProvider>,
    /// The pipeline run id of a provider whose variable is mapped.
    pub run_id: Option<String>,
    /// The job name.
    pub task_name: Option<String>,
    /// The job run id.
    pub task_run_id: Option<String>,
    /// The 1-based attempt of the whole run (GitHub).
    pub run_attempt: Option<u64>,
    /// The 1-based attempt of the job (GitLab).
    pub job_attempt: Option<u64>,
}

impl CiEnvironment {
    /// Reads the CI variables through `ocx_env`; an empty variable counts as unset. Only the
    /// detected provider's variables are consulted, so another provider's ids never leak in.
    pub fn from_env() -> Self {
        let provider = detect();
        let mut ci = Self {
            provider,
            ..Self::default()
        };
        match provider {
            Some(CiProvider::Github) => {
                ci.run_id = ocx_env::GITHUB_RUN_ID.get();
                ci.task_name = ocx_env::GITHUB_JOB.get();
                ci.run_attempt = count(&ocx_env::GITHUB_RUN_ATTEMPT).filter(|attempt| *attempt >= 1);
            }
            Some(CiProvider::Gitlab) => {
                ci.run_id = ocx_env::CI_PIPELINE_ID.get();
                ci.task_name = ocx_env::CI_JOB_NAME.get();
                ci.task_run_id = ocx_env::CI_JOB_ID.get();
                // GitLab counts retries from 0; the key is the 1-based attempt.
                ci.job_attempt = count(&ocx_env::CI_JOB_RETRY_COUNT)
                    .and_then(|retries| retries.checked_add(1))
                    .filter(|attempt| i64::try_from(*attempt).is_ok());
            }
            _ => {}
        }
        ci
    }

    /// The resource attributes this environment contributes, in key order. Absent values are omitted.
    pub(crate) fn attributes(&self) -> Vec<(&'static str, Value)> {
        let Some(provider) = self.provider else {
            return Vec::new();
        };
        let mut attributes = vec![(keys::CI_PROVIDER, provider.as_str().into())];
        for (key, value) in [
            (keys::CICD_PIPELINE_RUN_ID, &self.run_id),
            (keys::CICD_PIPELINE_TASK_NAME, &self.task_name),
            (keys::CICD_PIPELINE_TASK_RUN_ID, &self.task_run_id),
        ] {
            if let Some(value) = value {
                attributes.push((key, value.as_str().into()));
            }
        }
        for (key, value) in [
            (keys::CI_RUN_ATTEMPT, self.run_attempt),
            (keys::CI_JOB_ATTEMPT, self.job_attempt),
        ] {
            if let Some(value) = value {
                attributes.push((key, value.into()));
            }
        }
        attributes
    }
}

/// The first provider whose variables match, in the order the reference page documents.
fn detect() -> Option<CiProvider> {
    let jenkins = ocx_env::JENKINS_URL.get().is_some() && ocx_env::BUILD_ID.get().is_some();
    [
        (truthy(&ocx_env::GITHUB_ACTIONS), CiProvider::Github),
        (truthy(&ocx_env::GITLAB_CI), CiProvider::Gitlab),
        (truthy(&ocx_env::BUILDKITE), CiProvider::Buildkite),
        (truthy(&ocx_env::CIRCLECI), CiProvider::Circleci),
        (truthy(&ocx_env::TF_BUILD), CiProvider::Azure),
        (jenkins, CiProvider::Jenkins),
        (truthy(&ocx_env::CI), CiProvider::Other),
    ]
    .into_iter()
    .find_map(|(matched, provider)| matched.then_some(provider))
}

/// `var` as a non-negative integer that fits an `i64`, the type the attribute has on the wire;
/// anything else, a sign or a space included, is absent.
fn count(var: &'static EnvVar) -> Option<u64> {
    let text = var.get()?;
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    u64::try_from(text.parse::<i64>().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_env::EnvVar;
    use serde_json::{Value, json};

    /// Resolves the CI environment from exactly `vars`, whatever the developer's shell holds.
    fn resolve(vars: &[(&'static EnvVar, &str)]) -> CiEnvironment {
        let env = ocx_env::overrides::lock();
        env.hermetic("/");
        for (var, value) in vars {
            env.set(var, *value);
        }
        CiEnvironment::from_env()
    }

    fn pair(key: &'static str, value: impl Into<Value>) -> (&'static str, Value) {
        (key, value.into())
    }

    fn provider(vars: &[(&'static EnvVar, &str)]) -> Option<&'static str> {
        resolve(vars).provider.map(CiProvider::as_str)
    }

    #[test]
    fn ci_detection_table() {
        let github = resolve(&[
            (&ocx_env::GITHUB_ACTIONS, "true"),
            (&ocx_env::CI, "true"),
            (&ocx_env::GITHUB_RUN_ID, "11"),
            (&ocx_env::GITHUB_JOB, "build"),
            (&ocx_env::GITHUB_RUN_ATTEMPT, "2"),
            // GitLab ids never leak into a GitHub run.
            (&ocx_env::CI_JOB_ID, "9"),
            (&ocx_env::CI_JOB_RETRY_COUNT, "4"),
        ]);
        assert_eq!(
            github.attributes(),
            [
                pair("sh.ocx.ci.provider", "github"),
                pair("cicd.pipeline.run.id", "11"),
                pair("cicd.pipeline.task.name", "build"),
                pair("sh.ocx.ci.run.attempt", 2),
            ]
        );

        let gitlab = resolve(&[
            (&ocx_env::GITLAB_CI, "true"),
            (&ocx_env::CI, "true"),
            (&ocx_env::CI_PIPELINE_ID, "22"),
            (&ocx_env::CI_JOB_NAME, "test"),
            (&ocx_env::CI_JOB_ID, "33"),
            (&ocx_env::CI_JOB_RETRY_COUNT, "2"),
            (&ocx_env::GITHUB_RUN_ID, "ignored"),
            (&ocx_env::GITHUB_RUN_ATTEMPT, "7"),
        ]);
        assert_eq!(
            gitlab.attributes(),
            [
                pair("sh.ocx.ci.provider", "gitlab"),
                pair("cicd.pipeline.run.id", "22"),
                pair("cicd.pipeline.task.name", "test"),
                pair("cicd.pipeline.task.run.id", "33"),
                pair("sh.ocx.ci.job.attempt", 3),
            ]
        );

        // The tag only: no id or attempt for a provider the mapping does not cover.
        for (vars, tag) in [
            (vec![(&ocx_env::BUILDKITE, "true")], "buildkite"),
            (vec![(&ocx_env::CIRCLECI, "true")], "circleci"),
            (vec![(&ocx_env::TF_BUILD, "True")], "azure"),
            (
                vec![(&ocx_env::JENKINS_URL, "https://ci.example"), (&ocx_env::BUILD_ID, "5")],
                "jenkins",
            ),
        ] {
            let mut vars = vars.iter().map(|(v, s)| (*v, *s)).collect::<Vec<_>>();
            vars.push((&ocx_env::CI, "true"));
            vars.push((&ocx_env::GITHUB_RUN_ID, "ignored"));
            vars.push((&ocx_env::GITHUB_RUN_ATTEMPT, "3"));
            assert_eq!(resolve(&vars).attributes(), [pair("sh.ocx.ci.provider", tag)], "{tag}");
        }

        assert_eq!(provider(&[(&ocx_env::CI, "true")]), Some("other"));
        assert!(resolve(&[]).attributes().is_empty());
        assert_eq!(resolve(&[]).provider, None);

        let empty_ids = resolve(&[
            (&ocx_env::GITLAB_CI, "true"),
            (&ocx_env::CI_PIPELINE_ID, ""),
            (&ocx_env::CI_JOB_NAME, ""),
        ]);
        assert_eq!(empty_ids.attributes(), [pair("sh.ocx.ci.provider", "gitlab")]);
    }

    #[test]
    fn ci_provider_precedence() {
        let all = [
            (&ocx_env::GITHUB_ACTIONS, "true"),
            (&ocx_env::GITLAB_CI, "true"),
            (&ocx_env::BUILDKITE, "true"),
            (&ocx_env::CIRCLECI, "true"),
            (&ocx_env::TF_BUILD, "true"),
            (&ocx_env::JENKINS_URL, "https://ci.example"),
            (&ocx_env::BUILD_ID, "5"),
            (&ocx_env::CI, "true"),
        ];
        // Dropping the front runner each time walks the documented order.
        for (skipped, expected) in ["github", "gitlab", "buildkite", "circleci", "azure", "jenkins", "other"]
            .iter()
            .enumerate()
        {
            // Jenkins needs both of its variables, so they leave together.
            let start = if *expected == "other" { 7 } else { skipped };
            assert_eq!(provider(&all[start..]), Some(*expected));
        }
    }

    #[test]
    fn jenkins_needs_the_url_and_the_build_id() {
        assert_eq!(provider(&[(&ocx_env::JENKINS_URL, "https://ci.example")]), None);
        assert_eq!(provider(&[(&ocx_env::BUILD_ID, "5")]), None);
        // `BUILD_ID` alone is common outside Jenkins, so a bare `CI` still reads as `other`.
        assert_eq!(
            provider(&[(&ocx_env::JENKINS_URL, "https://ci.example"), (&ocx_env::CI, "true")]),
            Some("other")
        );
    }

    #[test]
    fn attempts_parse_as_ints_or_are_absent() {
        let github = |text| resolve(&[(&ocx_env::GITHUB_ACTIONS, "true"), (&ocx_env::GITHUB_RUN_ATTEMPT, text)]);
        assert_eq!(github("2").run_attempt, Some(2));
        assert_eq!(
            github("9223372036854775807").run_attempt,
            Some(9_223_372_036_854_775_807)
        );
        for bad in ["0", "x", "-1", "+2", "1.5", "2 ", "9223372036854775808"] {
            assert_eq!(github(bad).run_attempt, None, "{bad:?}");
        }
        assert_eq!(github("x").attributes(), [pair("sh.ocx.ci.provider", "github")]);

        let gitlab = |text| resolve(&[(&ocx_env::GITLAB_CI, "true"), (&ocx_env::CI_JOB_RETRY_COUNT, text)]);
        assert_eq!(gitlab("0").job_attempt, Some(1));
        assert_eq!(gitlab("2").job_attempt, Some(3));
        // The last two cannot be an `i64` attempt, which is the documented type on the wire.
        for bad in ["x", "-1", "+1", "", "9223372036854775807", "9223372036854775808"] {
            assert_eq!(gitlab(bad).job_attempt, None, "{bad:?}");
        }
        assert_eq!(gitlab("0").attributes()[1], pair("sh.ocx.ci.job.attempt", json!(1)));
    }
}
