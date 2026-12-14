// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Keys of the trust tables that no reader knows.
//!
//! The deserializers stay tolerant so an entry from a newer ocx degrades to its known parts. A project `ocx.toml`
//! is not a fleet-wide payload, so a typo there is reported instead of tolerated in silence: `buider` would
//! otherwise drop a builder pin without a word.

/// One key outside the known set of its table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKey {
    /// Where the key sits, for example `trust.policy[0].signers[1]`.
    pub table: String,
    /// The key itself.
    pub key: String,
}

const TRUST_KEYS: &[&str] = &["policy"];
// `system_locked` is `serde(skip)`: a written one is ignored, and the security boundary depends on it.
const POLICY_KEYS: &[&str] = &["scope", "builder", "signers"];
const SCOPE_KEYS: &[&str] = &["include", "exclude"];
// `kind` is the serde tag of a signer entry.
const KEYLESS_KEYS: &[&str] = &[
    "kind",
    "identity",
    "identity_regexp",
    "oidc_issuer",
    "claims",
    "sigstore",
];
// `sigstore` is read only to be refused, so it is known although it is never serialized.
const KEY_KEYS: &[&str] = &["kind", "key", "key_pem", "sigstore"];

/// The keys of the `trust` value outside the known set, in table order.
///
/// A node that is not a table is skipped (the reader refuses it), as are the keys of a signer whose `kind` is
/// missing or unknown (a newer ocx wrote it) and every key under `claims`.
#[must_use]
pub fn unknown_keys(trust: &toml::Value) -> Vec<UnknownKey> {
    let mut found = Vec::new();
    let Some(trust_table) = trust.as_table() else {
        return found;
    };
    report(trust_table, TRUST_KEYS, "trust", &mut found);
    let Some(policies) = trust_table.get("policy").and_then(toml::Value::as_array) else {
        return found;
    };
    for (index, policy) in policies.iter().enumerate() {
        let Some(policy) = policy.as_table() else {
            continue;
        };
        let at = format!("trust.policy[{index}]");
        report(policy, POLICY_KEYS, &at, &mut found);
        if let Some(scope) = policy.get("scope").and_then(toml::Value::as_table) {
            report(scope, SCOPE_KEYS, &format!("{at}.scope"), &mut found);
        }
        let Some(signers) = policy.get("signers").and_then(toml::Value::as_array) else {
            continue;
        };
        for (signer_index, signer) in signers.iter().enumerate() {
            let Some(signer) = signer.as_table() else {
                continue;
            };
            let known = match signer.get("kind").and_then(toml::Value::as_str) {
                Some("keyless") => KEYLESS_KEYS,
                Some("key") => KEY_KEYS,
                _ => continue,
            };
            report(signer, known, &format!("{at}.signers[{signer_index}]"), &mut found);
        }
    }
    found
}

/// [`unknown_keys`] over the text of an `ocx.toml`; empty when the text does not parse or has no `[trust]`.
#[must_use]
pub fn unknown_keys_in_ocx_toml(text: &str) -> Vec<UnknownKey> {
    let Ok(root) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    root.get("trust").map(unknown_keys).unwrap_or_default()
}

fn report(table: &toml::Table, known: &[&str], at: &str, found: &mut Vec<UnknownKey>) {
    found.extend(
        table
            .keys()
            .filter(|key| !known.contains(&key.as_str()))
            .map(|key| UnknownKey {
                table: at.to_owned(),
                key: key.clone(),
            }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyMatcher, KeylessMatcher, ScopeSpec, SignerSpec, SigstoreAuthority, TrustConfig, TrustPolicy};

    fn trust_value(text: &str) -> toml::Value {
        text.parse::<toml::Table>().unwrap().remove("trust").unwrap()
    }

    fn unknown(table: &str, key: &str) -> UnknownKey {
        UnknownKey {
            table: table.to_owned(),
            key: key.to_owned(),
        }
    }

    #[test]
    fn a_policy_key_outside_the_known_set_is_reported() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nscope = \"a\"\nbuider = \"x\"\nsigners = []\n",
        ));
        assert_eq!(found, [unknown("trust.policy[0]", "buider")]);
    }

    #[test]
    fn a_key_directly_under_trust_is_reported() {
        let found = unknown_keys(&trust_value("[trust]\npolcy = []\n"));
        assert_eq!(found, [unknown("trust", "polcy")]);
    }

    #[test]
    fn a_scope_table_key_is_reported() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nscope = { include = [\"a\"], excludee = [\"b\"] }\n",
        ));
        assert_eq!(found, [unknown("trust.policy[0].scope", "excludee")]);
    }

    #[test]
    fn a_keyless_signer_key_is_reported() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nsigners = [{ kind = \"key\", key = \"k\" }, { kind = \"keyless\", identiy = \"x\" }]\n",
        ));
        assert_eq!(found, [unknown("trust.policy[0].signers[1]", "identiy")]);
    }

    #[test]
    fn a_key_signer_key_is_reported() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nsigners = [{ kind = \"keyless\", identity = \"i\" }, { kind = \"key\", keypem = \"k\" }]\n",
        ));
        assert_eq!(found, [unknown("trust.policy[0].signers[1]", "keypem")]);
    }

    #[test]
    fn system_locked_is_reported() {
        let found = unknown_keys(&trust_value("[[trust.policy]]\nsystem_locked = true\n"));
        assert_eq!(found, [unknown("trust.policy[0]", "system_locked")]);
    }

    #[test]
    fn claims_keys_are_never_reported() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nsigners = [{ kind = \"keyless\", claims = { anything = \"x\", \"1.3.6.1.4.1.57264.1.9\" = \"y\" } }]\n",
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn known_keys_are_silent() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nscope = { include = [\"a\"], exclude = [\"b\"] }\nbuilder = \"b\"\n\
             signers = [\n\
             { kind = \"keyless\", identity = \"i\", identity_regexp = \"r\", oidc_issuer = \"o\", claims = {}, sigstore = \"s\" },\n\
             { kind = \"key\", key = \"k\", key_pem = \"p\", sigstore = \"s\" },\n\
             ]\n",
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_unknown_kind_entry_is_skipped() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nsigners = [{ kind = \"hsm\", slot = 1 }, { slot = 2 }]\n",
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_key_signer_may_carry_sigstore_to_be_refused() {
        let found = unknown_keys(&trust_value(
            "[[trust.policy]]\nsigners = [{ kind = \"key\", key = \"k\", sigstore = \"s\" }]\n",
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    fn keys_of(value: &impl serde::Serialize) -> Vec<String> {
        let toml::Value::Table(table) = toml::Value::try_from(value).unwrap() else {
            panic!("a table")
        };
        table.keys().cloned().collect()
    }

    fn sorted(list: &[&str]) -> Vec<String> {
        let mut keys: Vec<String> = list.iter().map(|key| (*key).to_owned()).collect();
        keys.sort();
        keys
    }

    #[test]
    fn known_key_lists_match_the_serialized_fields() {
        let keyless = KeylessMatcher {
            identity: Some("i".into()),
            identity_regexp: Some("r".into()),
            oidc_issuer: Some("o".into()),
            claims: [("c".to_owned(), "v".to_owned())].into(),
            sigstore: Some(SigstoreAuthority::public()),
        };
        let key = KeyMatcher {
            key: Some("k".into()),
            key_pem: Some("p".into()),
            sigstore: Some("s".into()),
        };
        let set = ScopeSpec::Set {
            include: vec!["a".into()],
            exclude: vec!["b".into()],
        };
        let policy = TrustPolicy {
            scope: Some(set.clone()),
            builder: Some("b".into()),
            signers: vec![SignerSpec::Keyless(keyless.clone())],
            system_locked: true,
        };
        let config = TrustConfig {
            policy: vec![policy.clone()],
        };

        assert_eq!(keys_of(&config), sorted(TRUST_KEYS));
        // `system_locked` is skipped on serialize, and is deliberately not in the known set.
        assert_eq!(keys_of(&policy), sorted(POLICY_KEYS));
        assert_eq!(keys_of(&set), sorted(SCOPE_KEYS));
        // The serde tag `kind` rides on the enum, not on the matcher struct.
        let mut keyless_keys = keys_of(&SignerSpec::Keyless(keyless));
        keyless_keys.sort();
        assert_eq!(keyless_keys, sorted(KEYLESS_KEYS));
        // `sigstore` is `skip_serializing` on the key signer; the detector knows it so a refusal can name it.
        let mut key_keys = keys_of(&SignerSpec::Key(key));
        key_keys.push("sigstore".to_owned());
        key_keys.sort();
        assert_eq!(key_keys, sorted(KEY_KEYS));
    }
}
